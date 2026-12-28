//! The functions of extensions at work (epic 34, story 1;
//! dev-docs/10-extensions.md), with an nphp that has the extensions only
//! tests have, which the first test builds (`--features test-extensions`,
//! in `target/tested`):
//!
//! - the calls of `comparison/extension_calls/call_cases.txt`, in both
//!   modes, against PHP 8.5.13's kept answers;
//! - what every extension is checked for that only a run shows, written
//!   once and run for each one nphp has: the same output in both modes,
//!   nothing of a request seen by the next on either web server, and all
//!   its memory counted by `memory_limit`. (What its sources and its built
//!   code show is checked when nphp is built: `extension_interface_test.rs`.)
//!
//! With PHP (`PHP_BINARY`, or the `php` in PATH), when asked: that PHP
//! gives the kept answers, and that these checks fail for an extension made
//! to break them:
//!
//! ```text
//! cargo test --test extension_test -- --ignored --skip write_
//! ```
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// How long building nphp may take.
const BUILD_TIME_LIMIT: Duration = Duration::from_secs(1500);
/// How many scripts run at the same time.
const WORKER_COUNT: usize = 2;

fn find_workspace_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Cargo's `target` folder, where the nphp of this test run is.
fn find_target_folder() -> PathBuf {
    let program_path = Path::new(env!("CARGO_BIN_EXE_nphp"));
    let profile_folder = program_path.parent().expect("target/<profile>");
    profile_folder.parent().expect("target").to_path_buf()
}

/// Builds the nphp of a workspace, with the extensions of the tests.
fn build_nphp(workspace_folder: &Path, target_folder: &Path) -> PathBuf {
    let build_output = Command::new(env!("CARGO"))
        .current_dir(workspace_folder)
        .args(["build", "-p", "nphp", "--features", "test-extensions"])
        .arg("--target-dir")
        .arg(target_folder)
        .output_within(BUILD_TIME_LIMIT)
        .expect("cargo runs");
    assert!(
        build_output.status.success(),
        "{}",
        String::from_utf8_lossy(&build_output.stderr)
    );
    target_folder.join("debug/nphp")
}

/// The nphp with every extension there is, built once for all the tests.
fn find_tested_nphp() -> &'static Path {
    static TESTED_NPHP: OnceLock<PathBuf> = OnceLock::new();
    TESTED_NPHP.get_or_init(|| {
        build_nphp(
            &find_workspace_folder(),
            &find_target_folder().join("tested"),
        )
    })
}

/// A folder of a test's own, gone when the test ends.
struct TestFolder {
    folder_path: PathBuf,
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder_path);
    }
}

impl TestFolder {
    /// Tests that run at once may ask for one name: each folder has a number.
    fn create_folder(folder_name: &str) -> TestFolder {
        static FOLDER_COUNT: AtomicUsize = AtomicUsize::new(0);
        let folder_number = FOLDER_COUNT.fetch_add(1, Ordering::Relaxed);
        let folder_path = std::env::temp_dir().join(format!(
            "nphp-calls-{}-{folder_number}-{folder_name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&folder_path);
        std::fs::create_dir_all(&folder_path).expect("a folder");
        TestFolder { folder_path }
    }

    fn write_file(&self, file_name: &str, file_text: &str) {
        std::fs::write(self.folder_path.join(file_name), file_text).expect("the file");
    }

    /// A program run in the folder, with no ini file.
    fn create_command(&self, program_path: &Path) -> Command {
        let mut program_command = Command::new(program_path);
        program_command
            .current_dir(&self.folder_path)
            .env_remove("PHPRC")
            .env_remove("PHP_INI_SCAN_DIR");
        program_command
    }

    fn run_program(&self, program_path: &Path, argument_items: &[&str]) -> Output {
        self.create_command(program_path)
            .args(argument_items)
            .output_within_limit()
            .unwrap_or_else(|run_error| panic!("{}: {run_error}", program_path.display()))
    }

    /// Compiles a script: the program, and what nphp said.
    fn compile_script(&self, nphp_path: &Path, script_name: &str) -> (PathBuf, String) {
        let compile_output =
            self.run_program(nphp_path, &["compile", script_name, "-o", "program"]);
        assert!(compile_output.status.success(), "{compile_output:?}");
        assert!(compile_output.stderr.is_empty(), "{compile_output:?}");
        let said_text = String::from_utf8_lossy(&compile_output.stdout).into_owned();
        (self.folder_path.join("program"), said_text)
    }

    /// `main.php` in interpreter mode, then compiled: exit status and
    /// output of each. A script PHP doesn't start ends the compiler with
    /// PHP's answer.
    fn run_both_modes(&self, nphp_path: &Path) -> [ScriptAnswer; 2] {
        let interpreted_output = self.run_program(nphp_path, &["main.php"]);
        let mut compiled_output =
            self.run_program(nphp_path, &["compile", "main.php", "-o", "program"]);
        if compiled_output.status.success() {
            compiled_output = self.run_program(&self.folder_path.join("program"), &[]);
        }
        [interpreted_output, compiled_output].map(|script_output| self.read_answer(&script_output))
    }

    fn read_answer(&self, script_output: &Output) -> ScriptAnswer {
        let folder_text = self.folder_path.to_string_lossy();
        // A stack trace shows the first 15 bytes of a string.
        let cut_text = format!("'{}...'", &folder_text[..15]);
        let output_text = String::from_utf8_lossy(&script_output.stdout)
            .replace(folder_text.as_ref(), "ROOT")
            .replace(&cut_text, "'ROOT...'");
        ScriptAnswer {
            exit_code: script_output.status.code(),
            output_text: hide_byte_counts(&output_text),
        }
    }
}

/// What a script did.
#[derive(Clone, Debug, PartialEq)]
struct ScriptAnswer {
    exit_code: Option<i32>,
    output_text: String,
}

/// How many bytes a script asked for when it passed its memory limit is
/// nphp's own number: `N` here.
fn hide_byte_counts(output_text: &str) -> String {
    let mut text_parts = output_text.split("tried to allocate ");
    let mut hidden_text = text_parts.next().unwrap_or_default().to_string();
    for text_part in text_parts {
        hidden_text.push_str("tried to allocate N");
        hidden_text.push_str(text_part.trim_start_matches(|letter: char| letter.is_ascii_digit()));
    }
    hidden_text
}

/// Runs `run_item` for each item, a few at a time; what each gave, in order.
fn run_together<Item: Sync, Given: Send>(
    given_items: &[Item],
    run_item: impl Fn(usize, &Item) -> Given + Sync,
) -> Vec<Given> {
    let next_index = AtomicUsize::new(0);
    let mut found_items: Vec<(usize, Given)> = std::thread::scope(|thread_scope| {
        let run_threads: Vec<_> = (0..WORKER_COUNT)
            .map(|_| {
                thread_scope.spawn(|| {
                    let mut thread_items = Vec::new();
                    loop {
                        let item_index = next_index.fetch_add(1, Ordering::Relaxed);
                        let Some(given_item) = given_items.get(item_index) else {
                            return thread_items;
                        };
                        thread_items.push((item_index, run_item(item_index, given_item)));
                    }
                })
            })
            .collect();
        run_threads
            .into_iter()
            .flat_map(|run_thread| match run_thread.join() {
                Ok(thread_items) => thread_items,
                Err(panic_text) => std::panic::resume_unwind(panic_text),
            })
            .collect()
    });
    found_items.sort_by_key(|&(item_index, _)| item_index);
    found_items.into_iter().map(|(_, given)| given).collect()
}

/// The functions of `crates/extensions/test-twins`, and the function of
/// PHP each is written after: PHP runs a script with these in their place,
/// and nphp's answer is compared with their names in it.
const TWIN_NAMES: [(&str, &str); 11] = [
    ("Twin_Pad", "Str_Pad"),
    ("twin_pad", "str_pad"),
    ("twin_filter", "array_filter"),
    ("twin_merge", "array_merge"),
    ("twin_abs", "abs"),
    ("twin_fdiv", "fdiv"),
    ("twin_implode", "implode"),
    ("twin_is_scalar", "is_scalar"),
    ("twin_clear", "clearstatcache"),
    ("twin_keys", "array_keys"),
    ("twin_map", "array_map"),
];

fn use_twin_names(script_text: &str) -> String {
    let script_text = script_text.replace("TWIN_MAP", "ARRAY_MAP");
    TWIN_NAMES
        .iter()
        .fold(script_text, |script_text, (own_name, php_name)| {
            script_text.replace(own_name, php_name)
        })
}

/// A case of `call_cases.txt`.
#[derive(Default)]
struct CallCase {
    case_name: String,
    script_text: String,
    file_items: Vec<(String, String)>,
    /// What PHP runs, when it isn't the script.
    php_text: Option<String>,
    exit_code: i32,
    /// PHP's output.
    output_text: String,
}

fn find_case_path() -> PathBuf {
    find_workspace_folder().join("comparison/extension_calls/call_cases.txt")
}

/// The text before the first case, and the cases.
fn read_call_cases() -> (String, Vec<CallCase>) {
    let list_text = std::fs::read_to_string(find_case_path()).expect("the cases");
    let mut case_texts = list_text.split("##### ");
    let head_text = case_texts.next().unwrap_or_default().to_string();
    let call_cases = case_texts
        .map(|case_text| {
            let mut part_texts = case_text.split("\n--- ");
            let (case_name, script_text) = part_texts
                .next()
                .and_then(|first_text| first_text.split_once('\n'))
                .expect("a name and a script");
            let mut call_case = CallCase {
                case_name: case_name.to_string(),
                script_text: script_text.to_string(),
                ..CallCase::default()
            };
            for part_text in part_texts {
                let (head_line, body_text) = part_text.split_once('\n').unwrap_or((part_text, ""));
                match head_line.split_once(' ').unwrap_or((head_line, "")) {
                    ("file", file_name) => call_case
                        .file_items
                        .push((file_name.to_string(), body_text.to_string())),
                    ("php", _) => call_case.php_text = Some(body_text.to_string()),
                    ("answer", exit_code) => {
                        call_case.exit_code = exit_code.parse().expect("an exit status");
                        // The line's end after the output isn't PHP's.
                        call_case.output_text = body_text
                            .strip_suffix('\n')
                            .unwrap_or(body_text)
                            .to_string();
                    }
                    _ => panic!("{case_name}: {head_line}"),
                }
            }
            call_case
        })
        .collect();
    (head_text, call_cases)
}

/// Both modes give PHP's kept answer to each call: values, conversions,
/// messages, errors, stack traces, names, calls by a name, in `eval` and in
/// included files.
#[test]
fn gives_kept_answers() {
    let nphp_path = find_tested_nphp();
    let (_, call_cases) = read_call_cases();
    let wrong_texts: Vec<String> = run_together(&call_cases, |case_index, call_case| {
        let test_folder = TestFolder::create_folder(&format!("case-{case_index}"));
        test_folder.write_file("main.php", &call_case.script_text);
        for (file_name, file_text) in &call_case.file_items {
            test_folder.write_file(file_name, file_text);
        }
        let mut wrong_text = String::new();
        let mode_answers = test_folder.run_both_modes(nphp_path);
        for (mode_name, mode_answer) in ["interpreted", "compiled"].iter().zip(mode_answers) {
            let output_text = use_twin_names(&mode_answer.output_text);
            if mode_answer.exit_code != Some(call_case.exit_code)
                || output_text != call_case.output_text
            {
                wrong_text.push_str(&format!(
                    "=== {} ({mode_name}), exit {:?}\n{output_text}\n=== PHP, exit {}\n{}\n",
                    call_case.case_name,
                    mode_answer.exit_code,
                    call_case.exit_code,
                    call_case.output_text,
                ));
            }
        }
        wrong_text
    });
    let wrong_text = wrong_texts.concat();
    assert!(wrong_text.is_empty(), "{wrong_text}");
}

/// PHP's answer to a case.
fn ask_php(case_index: usize, call_case: &CallCase) -> ScriptAnswer {
    let php_path = std::env::var("PHP_BINARY").unwrap_or_else(|_| "php".to_string());
    let test_folder = TestFolder::create_folder(&format!("php-{case_index}"));
    let php_text = call_case
        .php_text
        .clone()
        .unwrap_or_else(|| use_twin_names(&call_case.script_text));
    test_folder.write_file("main.php", &php_text);
    for (file_name, file_text) in &call_case.file_items {
        test_folder.write_file(file_name, &use_twin_names(file_text));
    }
    // The setting whose default the tests' one has.
    let php_output = test_folder.run_program(
        Path::new(&php_path),
        &["-n", "-d", "user_agent=-", "main.php"],
    );
    test_folder.read_answer(&php_output)
}

#[test]
#[ignore = "needs PHP 8.5.13"]
fn gives_php_answers() {
    let (_, call_cases) = read_call_cases();
    let php_answers = run_together(&call_cases, ask_php);
    for (call_case, php_answer) in call_cases.iter().zip(php_answers) {
        let kept_answer = ScriptAnswer {
            exit_code: Some(call_case.exit_code),
            output_text: call_case.output_text.clone(),
        };
        assert_eq!(kept_answer, php_answer, "{}", call_case.case_name);
    }
}

/// `loaded_extensions.txt` has PHP's extensions in PHP's order, and the
/// functions it gives an extension are PHP's of that extension, in PHP's
/// order.
#[test]
#[ignore = "needs PHP 8.5.13"]
fn lists_extensions_in_order() {
    let list_text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("loaded_extensions.txt"),
    )
    .expect("the list");
    let ask_names = |php_code: &str| -> Vec<String> {
        let php_path = std::env::var("PHP_BINARY").unwrap_or_else(|_| "php".to_string());
        let php_output = Command::new(php_path)
            .args(["-n", "-r", php_code])
            .output_within_limit()
            .expect("PHP runs");
        assert!(php_output.status.success(), "{php_output:?}");
        String::from_utf8(php_output.stdout)
            .expect("names")
            .lines()
            .map(str::to_string)
            .collect()
    };
    let mut listed_names = Vec::new();
    for list_line in list_text.lines() {
        if list_line.starts_with('#') || list_line.trim().is_empty() {
            continue;
        }
        let (extension_name, function_text) = list_line.split_once(':').unwrap_or((list_line, ""));
        listed_names.push(extension_name.trim().to_string());
        let own_names: Vec<&str> = function_text.split_whitespace().collect();
        if own_names.is_empty() {
            continue;
        }
        let php_names = ask_names(&format!(
            "echo implode(PHP_EOL, get_extension_funcs('{}'));",
            extension_name.trim()
        ));
        let known_names: Vec<&str> = php_names
            .iter()
            .map(String::as_str)
            .filter(|php_name| own_names.contains(php_name))
            .collect();
        assert_eq!(own_names, known_names, "{extension_name}");
    }
    assert_eq!(
        listed_names,
        ask_names("echo implode(PHP_EOL, get_loaded_extensions());")
    );
}

#[test]
#[ignore = "writes PHP's answers in call_cases.txt again"]
fn write_php_answers() {
    let (mut list_text, call_cases) = read_call_cases();
    let php_answers = run_together(&call_cases, ask_php);
    for (call_case, php_answer) in call_cases.iter().zip(php_answers) {
        list_text.push_str(&format!(
            "##### {}\n{}",
            call_case.case_name, call_case.script_text
        ));
        for (file_name, file_text) in &call_case.file_items {
            list_text.push_str(&format!("\n--- file {file_name}\n{file_text}"));
        }
        if let Some(php_text) = &call_case.php_text {
            list_text.push_str(&format!("\n--- php\n{php_text}"));
        }
        let exit_code = php_answer.exit_code.expect("PHP ends");
        list_text.push_str(&format!(
            "\n--- answer {exit_code}\n{}\n",
            php_answer.output_text
        ));
    }
    std::fs::write(find_case_path(), list_text).expect("the cases are written");
}

/// Calls without end through a function of PHP end with PHP's error, not
/// with a crash: how deep they get is each engine's own.
#[test]
fn stops_endless_callbacks() {
    let test_folder = TestFolder::create_folder("endless");
    test_folder.write_file(
        "main.php",
        "<?php\nfunction call_again($value) { return twin_map('call_again', [$value]); }\ncall_again(1);\n",
    );
    for mode_answer in test_folder.run_both_modes(find_tested_nphp()) {
        assert_eq!(mode_answer.exit_code, Some(255));
        assert!(
            mode_answer
                .output_text
                .contains("PHP Fatal error:  Uncaught Error: Maximum call stack size of ")
                || mode_answer
                    .output_text
                    .contains("Fatal error: Uncaught Error: Maximum call stack size of "),
            "{}",
            &mode_answer.output_text[..mode_answer.output_text.len().min(500)]
        );
    }
}

/// A compiled program carries the extensions it could need, and no other;
/// nphp says which, with their size.
#[test]
fn carries_needed_extensions() {
    let nphp_path = find_tested_nphp();
    const EVERY_NAME: &[&str] = &["Core", "ctype", "probe", "Test twins"];
    for (script_text, carried_names) in [
        ("echo 1;", &[][..]),
        // A name that is known, wherever it is.
        ("echo probe_repeat('a');", &["probe"]),
        // A constant is its value when the program is compiled.
        ("echo PROBE_MOST_TIMES;", &[]),
        ("echo ini_get('probe.separator');", &["probe"]),
        ("ini_set('probe.separator', '+');", &["probe"]),
        ("echo call_user_func('Probe_Repeat', 'a');", &["probe"]),
        ("echo is_callable('twin_abs') ? 1 : 0;", &["Test twins"]),
        ("echo function_exists('probe_history') ? 1 : 0;", &["probe"]),
        ("echo defined('PROBE_MOST_TIMES') ? 1 : 0;", &["probe"]),
        (
            "register_shutdown_function('twin_abs', 1);",
            &["Test twins"],
        ),
        ("function f() { return twin_abs(1); }", &["Test twins"]),
        ("echo extension_loaded('probe') ? 1 : 0;", &["Core"]),
        ("echo ctype_digit('1') ? 1 : 0;", &["ctype"]),
        ("echo is_callable('CTYPE_alpha') ? 1 : 0;", &["ctype"]),
        // Names nphp has none of, and other settings.
        (
            "echo ini_get('memory_limit'), function_exists('nope') ? 1 : 0;",
            &[],
        ),
        // A name known only when it runs: all that could have it.
        ("$f = 'probe_' . 'repeat'; echo $f('a');", EVERY_NAME),
        ("$s = 'probe.' . 'separator'; echo ini_get($s);", &["probe"]),
        (
            "$c = 'PROBE_' . 'MOST_TIMES'; echo constant($c);",
            &["probe"],
        ),
        // The values of an array: the name may be among them.
        ("$l = [-1]; echo twin_abs(...$l);", &["Test twins"]),
        (
            "$l = [-1]; echo call_user_func_array('twin_abs', $l);",
            &["Test twins"],
        ),
        (
            "$l = [-1]; echo call_user_func('twin_abs', ...$l);",
            &["Test twins"],
        ),
        (
            "function g($l) { echo call_user_func(...$l); } g(['twin_abs', -1]);",
            EVERY_NAME,
        ),
        (
            "function g($l) { echo ini_get(...$l); } g(['probe.separator']);",
            &["probe"],
        ),
        (
            "function g($l) { echo call_user_func_array('ini_get', $l); } g(['x']);",
            EVERY_NAME,
        ),
        ("function g(...$l) { return func_get_args(); } g(1);", &[]),
        ("eval('echo 1;');", EVERY_NAME),
        ("$n = 'other' . '.php'; if (0) include $n;", EVERY_NAME),
    ] {
        let test_folder = TestFolder::create_folder("carried");
        test_folder.write_file("main.php", &format!("<?php\n{script_text}\n"));
        let (program_path, said_text) = test_folder.compile_script(nphp_path, "main.php");
        let found_names: Vec<&str> = said_text
            .lines()
            .filter_map(|said_line| {
                let (extension_name, size_text) = said_line
                    .strip_prefix("nphp: program has the extension ")?
                    .rsplit_once(": ")?;
                let piece_size: u64 = size_text.strip_suffix(" bytes")?.parse().ok()?;
                (piece_size > 0).then_some(extension_name)
            })
            .collect();
        assert_eq!(found_names, carried_names, "{script_text}\n{said_text}");
        // The program has their code, and not the others'.
        let program_bytes = std::fs::read(program_path).expect("the program");
        let run_bytes = read_run_bytes(&program_bytes);
        for (extension_name, known_text) in [
            ("probe", "must be between 0 and "),
            ("Test twins", "clear_realpath_cache"),
        ] {
            // The script may name it too.
            let is_carried = program_bytes
                .windows(known_text.len())
                .any(|program_text| program_text == known_text.as_bytes());
            assert_eq!(
                is_carried,
                carried_names.contains(&extension_name) || script_text.contains(known_text),
                "{script_text}: {extension_name}"
            );
            // Its texts are constant data, which can't be run.
            assert!(
                !run_bytes
                    .windows(known_text.len())
                    .any(|run_text| run_text == known_text.as_bytes()),
                "{script_text}: {extension_name} is mapped to run"
            );
        }
    }
}

/// What a compiled program maps to run.
fn read_run_bytes(program_bytes: &[u8]) -> Vec<u8> {
    const RUN_FLAG: u64 = 1;
    let read_number = |start_offset: usize, byte_count: usize| {
        program_bytes[start_offset..start_offset + byte_count]
            .iter()
            .rev()
            .fold(0, |number_value: u64, number_byte| {
                number_value << 8 | u64::from(*number_byte)
            })
    };
    let header_count = read_number(56, 2) as usize;
    (0..header_count)
        .map(|header_index| 64 + 56 * header_index)
        .filter(|header_offset| read_number(header_offset + 4, 4) & RUN_FLAG != 0)
        .flat_map(|header_offset| {
            let start_offset = read_number(header_offset + 8, 8) as usize;
            let part_length = read_number(header_offset + 32, 8) as usize;
            program_bytes[start_offset..start_offset + part_length].to_vec()
        })
        .collect()
}

/// The code of an extension a program could name only when it runs is
/// mapped to be read, which holds no memory, until something of it is
/// found: a function, a setting or a constant.
#[test]
fn opens_found_extensions() {
    let nphp_path = find_tested_nphp();
    for (found_text, opened_count) in [
        ("$n = 'str'; echo function_exists($n . 'len') ? 1 : 0;", 0),
        ("$n = 'twin'; $f = $n . '_abs'; echo $f(-1);", 1),
        ("$n = 'probe'; echo ini_get($n . '.separator');", 1),
        ("$n = 'PROBE'; echo constant($n . '_MOST_TIMES');", 1),
        ("eval('echo twin_abs(-1), probe_repeat(1);');", 2),
    ] {
        let test_folder = TestFolder::create_folder("opened");
        // The pieces of the extensions are at 0x38000000 and above.
        test_folder.write_file(
            "main.php",
            &format!("<?php\neval('');\n{found_text}\necho \"\\n\";\n$m = '/maps'; include '/proc/self' . $m;\n"),
        );
        let (program_path, _) = test_folder.compile_script(nphp_path, "main.php");
        let output_bytes = test_folder.run_program(&program_path, &[]).stdout;
        let output_text = String::from_utf8_lossy(&output_bytes);
        let count_maps = |access_text: &str| {
            output_text
                .lines()
                .filter(|map_line| map_line.starts_with("38") && map_line.contains(access_text))
                .count()
        };
        assert_eq!(
            count_maps(" r-xp "),
            opened_count,
            "{found_text}\n{output_text}"
        );
        assert!(count_maps(" r--p ") >= 3, "{output_text}");
        assert_eq!(count_maps(" rw"), 0, "{output_text}");
    }
}

/// Refuses `mprotect` to what the calling process runs next, as a machine
/// with no memory left would.
#[cfg(target_os = "linux")]
fn refuse_opening() -> std::io::Result<()> {
    #[repr(C)]
    struct FilterStep {
        step_code: u16,
        true_jump: u8,
        false_jump: u8,
        step_value: u32,
    }
    #[repr(C)]
    struct FilterProgram {
        step_count: u16,
        first_step: *const FilterStep,
    }
    unsafe extern "C" {
        fn prctl(option_number: i32, ...) -> i32;
    }
    const SET_SECCOMP: i32 = 22;
    const SET_NO_NEW_PRIVILEGES: i32 = 38;
    const FILTER_MODE: u64 = 2;
    const MPROTECT_NUMBER: u32 = 10;
    const MEMORY_ERROR: u32 = 12;
    let create_step = |step_code, false_jump, step_value| FilterStep {
        step_code,
        true_jump: 0,
        false_jump,
        step_value,
    };
    let filter_steps = [
        // The system call's number; is it that one?
        create_step(0x20, 0, 0),
        create_step(0x15, 1, MPROTECT_NUMBER),
        // It fails; any other goes on.
        create_step(0x06, 0, 0x0005_0000 | MEMORY_ERROR),
        create_step(0x06, 0, 0x7FFF_0000),
    ];
    let filter_program = FilterProgram {
        step_count: filter_steps.len() as u16,
        first_step: filter_steps.as_ptr(),
    };
    // Safety: the numbers are Linux's, and it copies the filter.
    let is_set = unsafe {
        prctl(SET_NO_NEW_PRIVILEGES, 1u64, 0u64, 0u64, 0u64) == 0
            && prctl(SET_SECCOMP, FILTER_MODE, &raw const filter_program) == 0
    };
    if is_set {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// A program that Linux doesn't let run the code of an extension it finds
/// says so, after its output, and ends as nphp's other stops do.
#[test]
#[cfg(target_os = "linux")]
fn says_opening_failure() {
    use std::os::unix::process::CommandExt;
    let nphp_path = find_tested_nphp();
    for found_text in [
        "$n = 'twin'; $f = $n . '_abs'; echo $f(-1);",
        "$n = 'probe'; echo ini_get($n . '.separator');",
        "eval('echo twin_abs(-1);');",
    ] {
        let test_folder = TestFolder::create_folder("refused");
        test_folder.write_file(
            "main.php",
            &format!("<?php\necho 'before';\n{found_text}\n"),
        );
        let (program_path, _) = test_folder.compile_script(nphp_path, "main.php");
        let mut run_command = Command::new(program_path);
        // Safety: it only calls the system, between fork and exec.
        unsafe { run_command.pre_exec(refuse_opening) };
        let program_output = run_command.output_within_limit().expect("the program runs");
        assert_eq!(program_output.status.code(), Some(255), "{found_text}");
        assert_eq!(
            (
                String::from_utf8_lossy(&program_output.stdout).as_ref(),
                String::from_utf8_lossy(&program_output.stderr).as_ref(),
            ),
            (
                "before",
                "nphp: cannot make the code of an extension ready to run\n"
            ),
            "{found_text}"
        );
    }
}

/// A setting of an extension from the command line, an ini file and the
/// compiler's options, as one of nphp's own.
#[test]
fn reads_extension_settings() {
    let nphp_path = find_tested_nphp();
    let test_folder = TestFolder::create_folder("settings");
    test_folder.write_file(
        "main.php",
        "<?php\necho probe_repeat('a'), ini_get('probe.separator');\n",
    );
    test_folder.write_file("own.ini", "probe.separator = \" + \"\n");
    test_folder.write_file("bad.ini", "probe.separator = 123456789\n");
    for (option_items, expected_text) in [
        (&[][..], "a-a-"),
        (&["-d", "probe.separator=+"], "a+a+"),
        (&["-c", "own.ini"], "a + a + "),
        (&["-c", "own.ini", "-d", "probe.separator=*"], "a*a*"),
        // One the extension refuses leaves the default, as PHP does.
        (&["-c", "bad.ini"], "a-a-"),
        (&["-d", "probe.separator=123456789"], "a-a-"),
    ] {
        let run_items = [option_items, &["main.php"]].concat();
        let interpreted_output = test_folder.run_program(nphp_path, &run_items);
        let compile_items = [&["compile"], option_items, &["main.php", "-o", "program"]].concat();
        let compile_output = test_folder.run_program(nphp_path, &compile_items);
        assert!(compile_output.status.success(), "{compile_output:?}");
        let compiled_output =
            test_folder.run_program(&test_folder.folder_path.join("program"), &[]);
        for mode_output in [interpreted_output, compiled_output] {
            assert_eq!(
                String::from_utf8_lossy(&mode_output.stdout),
                expected_text,
                "{option_items:?}"
            );
        }
    }
}

/// An extension as the checks of a run see it.
struct CheckedExtension {
    function_names: Vec<String>,
    setting_names: Vec<String>,
}

/// The extensions of a workspace: the names in quotes in the sources of
/// each that nphp knows as a function's or a setting's.
fn list_checked_extensions(nphp_path: &Path, workspace_folder: &Path) -> Vec<CheckedExtension> {
    let extension_folder = workspace_folder.join("crates/extensions");
    std::fs::read_dir(extension_folder)
        .expect("the extensions")
        .map(|folder_entry| {
            let source_folder = folder_entry.expect("a folder").path().join("src");
            let mut quoted_names = Vec::new();
            for source_entry in std::fs::read_dir(source_folder).expect("its sources") {
                let source_path = source_entry.expect("a source").path();
                let source_text = std::fs::read_to_string(source_path).expect("text");
                quoted_names.extend(
                    source_text
                        .split('"')
                        .skip(1)
                        .step_by(2)
                        .filter(|quoted_text| {
                            !quoted_text.is_empty()
                                && quoted_text.chars().all(|letter| {
                                    letter.is_ascii_alphanumeric() || "_.".contains(letter)
                                })
                        })
                        .map(str::to_string),
                );
            }
            quoted_names.sort();
            quoted_names.dedup();
            let mut script_text = String::from("<?php\n");
            for quoted_name in &quoted_names {
                script_text.push_str(&format!(
                    "echo function_exists('{quoted_name}') ? 'f' : (ini_get('{quoted_name}') !== false ? 's' : '-');\n"
                ));
            }
            let test_folder = TestFolder::create_folder("names");
            test_folder.write_file("main.php", &script_text);
            let known_kinds = test_folder.run_program(nphp_path, &["main.php"]).stdout;
            assert_eq!(known_kinds.len(), quoted_names.len());
            let list_kind = |name_kind: u8| {
                let kind_names = quoted_names.iter().zip(&known_kinds);
                kind_names
                    .filter(|&(_, &known_kind)| known_kind == name_kind)
                    .map(|(quoted_name, _)| quoted_name.clone())
                    .collect()
            };
            CheckedExtension {
                function_names: list_kind(b'f'),
                setting_names: list_kind(b's'),
            }
        })
        .collect()
}

/// Values of every type, each kind first in its most usual form.
const VALUE_TEXTS: [&str; 16] = [
    "'abc'",
    "7",
    "[3, 'k' => 'v']",
    "2.5",
    "true",
    "null",
    "''",
    "'12'",
    "0",
    "-3",
    "[]",
    "false",
    "'keep_value'",
    "PHP_INT_MAX",
    "'x' . $number",
    "1e300",
];

/// What the scripts of the checks start with. A value is shown whole.
const CHECK_HEAD: &str = r#"<?php
function keep_value($value = 1, $other = 2) { return $value; }
function show_value($value) {
    if ($value === null) { echo "null"; }
    elseif ($value === true) { echo "true"; }
    elseif ($value === false) { echo "false"; }
    elseif ($value === (array)$value) {
        echo "[";
        foreach ($value as $key => $item) { echo $key, "=>"; show_value($item); echo ","; }
        echo "]";
    } elseif ($value === (string)$value) { echo "'", $value, "'"; }
    else { echo $value; }
}
$number = 5;
"#;

/// Calls of a function: with no value, each one, many pairs, and some of
/// more.
fn list_calls(function_name: &str) -> Vec<String> {
    let mut call_texts = vec![format!("{function_name}()")];
    for value_text in VALUE_TEXTS {
        call_texts.push(format!("{function_name}({value_text})"));
    }
    for first_text in &VALUE_TEXTS[..8] {
        for second_text in &VALUE_TEXTS[..13] {
            call_texts.push(format!("{function_name}({first_text}, {second_text})"));
        }
    }
    // Always the same numbers, so that a failure comes again.
    let mut random_state = 88_172_645_463_325_252_u64;
    for call_index in 0..60 {
        let value_texts: Vec<&str> = (0..3 + call_index % 3)
            .map(|_| {
                random_state ^= random_state << 13;
                random_state ^= random_state >> 7;
                random_state ^= random_state << 17;
                VALUE_TEXTS[random_state as usize % 14]
            })
            .collect();
        call_texts.push(format!("{function_name}({})", value_texts.join(", ")));
    }
    call_texts
}

/// The calls of an extension's functions, those that end the script apart.
struct ProbedCalls {
    whole_calls: Vec<String>,
    stopped_calls: Vec<String>,
}

fn probe_calls(nphp_path: &Path, checked_extension: &CheckedExtension) -> ProbedCalls {
    let call_texts: Vec<String> = checked_extension
        .function_names
        .iter()
        .flat_map(|function_name| list_calls(function_name))
        .collect();
    let ends_whole = run_together(&call_texts, |call_index, call_text| {
        let test_folder = TestFolder::create_folder(&format!("probe-{call_index}"));
        test_folder.write_file("main.php", &format!("{CHECK_HEAD}{call_text};\n"));
        let script_output = test_folder.run_program(nphp_path, &["main.php"]);
        let exit_code = script_output.status.code();
        assert!(
            matches!(exit_code, Some(0 | 255)),
            "{call_text}: {script_output:?}"
        );
        exit_code == Some(0)
    });
    let mut probed_calls = ProbedCalls {
        whole_calls: Vec::new(),
        stopped_calls: Vec::new(),
    };
    for (call_text, ends_whole) in call_texts.into_iter().zip(ends_whole) {
        if ends_whole {
            probed_calls.whole_calls.push(call_text);
        } else {
            probed_calls.stopped_calls.push(call_text);
        }
    }
    probed_calls
}

/// A page with every call that doesn't end it, each on a line of its own,
/// then a change of each setting.
fn write_check_page(checked_extension: &CheckedExtension, probed_calls: &ProbedCalls) -> String {
    let mut page_text = String::from(CHECK_HEAD);
    for setting_name in &checked_extension.setting_names {
        page_text.push_str(&format!(
            "show_value(ini_get('{setting_name}')); echo \" {setting_name}\\n\";\n"
        ));
    }
    for call_text in &probed_calls.whole_calls {
        let shown_text = format!("{call_text:?}").replace('$', "\\$");
        page_text.push_str(&format!(
            "show_value({call_text}); echo \" \", {shown_text}, \"\\n\";\n"
        ));
    }
    for setting_name in &checked_extension.setting_names {
        page_text.push_str(&format!("ini_set('{setting_name}', '1');\n"));
    }
    page_text
}

/// The lines that differ in two outputs, a few of them.
fn list_other_lines(first_text: &str, second_text: &str) -> String {
    let line_pairs = first_text.lines().zip(second_text.lines());
    let mut other_lines: Vec<String> = line_pairs
        .filter(|(first_line, second_line)| first_line != second_line)
        .take(8)
        .map(|(first_line, second_line)| format!("{first_line} | {second_line}"))
        .collect();
    if first_text.lines().count() != second_text.lines().count() {
        other_lines.push("one has more lines".to_string());
    }
    other_lines.join("\n")
}

/// The same output in both modes: of the page with every whole call, and of
/// calls that end the script, a few for each function.
fn check_same_output(nphp_path: &Path, page_text: &str, probed_calls: &ProbedCalls) -> Vec<String> {
    const CALLS_PER_FUNCTION: usize = 12;
    let mut script_texts = vec![page_text.to_string()];
    let mut taken_counts: Vec<(&str, usize)> = Vec::new();
    for stopped_call in &probed_calls.stopped_calls {
        let function_name = stopped_call.split('(').next().unwrap_or_default();
        match taken_counts
            .iter_mut()
            .find(|(taken_name, _)| *taken_name == function_name)
        {
            Some((_, taken_count)) => *taken_count += 1,
            None => taken_counts.push((function_name, 1)),
        }
        if taken_counts.iter().any(|&(taken_name, taken_count)| {
            taken_name == function_name && taken_count <= CALLS_PER_FUNCTION
        }) {
            script_texts.push(format!("{CHECK_HEAD}show_value({stopped_call});\n"));
        }
    }
    run_together(&script_texts, |script_index, script_text| {
        let test_folder = TestFolder::create_folder(&format!("modes-{script_index}"));
        test_folder.write_file("main.php", script_text);
        let [interpreted_answer, compiled_answer] = test_folder.run_both_modes(nphp_path);
        (interpreted_answer != compiled_answer).then(|| {
            let last_line = script_text.lines().next_back().unwrap_or_default();
            format!(
                "not the same in both modes ({last_line}):\n{}",
                list_other_lines(
                    &interpreted_answer.output_text,
                    &compiled_answer.output_text
                )
            )
        })
    })
    .into_iter()
    .flatten()
    .collect()
}

/// A server, stopped when it is dropped.
struct RunningServer {
    server_process: Child,
    server_port: u16,
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        let _ = self.server_process.kill();
        let _ = self.server_process.wait();
    }
}

impl RunningServer {
    fn start_server(mut server_command: Command) -> RunningServer {
        // Free now, and below the ports Linux gives by itself.
        let first_port = 11_000 + (std::process::id() % 18_000) as u16;
        let server_port = (first_port..32_000)
            .find(|&server_port| TcpListener::bind(("127.0.0.1", server_port)).is_ok())
            .expect("a free port");
        let server_process = server_command
            .args(["--http", &format!("127.0.0.1:{server_port}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the server starts");
        let start_time = Instant::now();
        while TcpStream::connect(("127.0.0.1", server_port)).is_err() {
            assert!(start_time.elapsed() < Duration::from_secs(20), "no server");
            std::thread::sleep(Duration::from_millis(20));
        }
        RunningServer {
            server_process,
            server_port,
        }
    }

    fn ask_page(&self) -> String {
        let mut tcp_stream =
            TcpStream::connect(("127.0.0.1", self.server_port)).expect("it listens");
        tcp_stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .expect("a time limit");
        tcp_stream
            .write_all(b"GET /index.php HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .expect("it reads");
        let mut answer_bytes = Vec::new();
        tcp_stream
            .read_to_end(&mut answer_bytes)
            .expect("it answers");
        String::from_utf8_lossy(&answer_bytes).into_owned()
    }
}

/// Nothing of a request in the next: both web servers answer the page many
/// times, more than they have workers, always the same.
fn check_request_ends(nphp_path: &Path, page_text: &str) -> Vec<String> {
    const REQUEST_COUNT: usize = 24;
    let test_folder = TestFolder::create_folder("requests");
    test_folder.write_file("index.php", page_text);
    let (program_path, _) = test_folder.compile_script(nphp_path, "index.php");
    let mut serve_command = test_folder.create_command(nphp_path);
    serve_command.arg("serve").arg(&test_folder.folder_path);
    let mut found_lines = Vec::new();
    for (server_name, server_command) in [
        ("nphp serve", serve_command),
        (
            "the compiled program",
            test_folder.create_command(&program_path),
        ),
    ] {
        let running_server = RunningServer::start_server(server_command);
        let first_answer = running_server.ask_page();
        assert!(
            first_answer.starts_with("HTTP/1.1 200"),
            "{server_name}: {first_answer}"
        );
        let other_answer = (1..REQUEST_COUNT)
            .map(|_| running_server.ask_page())
            .find(|later_answer| *later_answer != first_answer);
        if let Some(other_answer) = other_answer {
            found_lines.push(format!(
                "a request sees one before it ({server_name}):\n{}",
                list_other_lines(&first_answer, &other_answer)
            ));
        }
    }
    found_lines
}

/// All its memory is counted: what the process holds grows no more than the
/// script's own count of it says, for calls with large values whose results
/// are kept, whether the script ends or passes its limit.
fn check_counted_memory(nphp_path: &Path, probed_calls: &ProbedCalls) -> Vec<String> {
    /// How much a process may hold beside what the script counts and the
    /// pages of its program.
    const UNCOUNTED_KIB: u64 = 4 << 10;
    // Calls with a string or an array, which are made large.
    let mut large_calls: Vec<(String, String)> = Vec::new();
    for whole_call in &probed_calls.whole_calls {
        let function_name = whole_call.split('(').next().unwrap_or_default();
        let has_block = ["'abc'", "[3, 'k' => 'v']"]
            .iter()
            .any(|small_text| whole_call.contains(small_text));
        let taken_count = large_calls
            .iter()
            .filter(|(_, taken_call)| taken_call.starts_with(&format!("{function_name}(")))
            .count();
        if (has_block || whole_call.ends_with("()")) && taken_count < 6 {
            let large_call = whole_call
                .replace("'abc'", "$large_text")
                .replace("[3, 'k' => 'v']", "$large_list");
            large_calls.push((whole_call.clone(), large_call));
        }
    }
    run_together(&large_calls, |call_index, (whole_call, large_call)| {
        let script_text = format!(
            "{CHECK_HEAD}
ini_set('memory_limit', '48M');
function show_memory() {{ echo \"\\ncounted: \", memory_get_peak_usage(), \"\\n\"; $name = '/status'; include '/proc/self' . $name; }}
register_shutdown_function('show_memory');
$large_text = 'x';
for ($turn = 0; $turn < 20; $turn++) {{ $large_text = $large_text . $large_text; }}
$large_list = [];
for ($turn = 0; $turn < 20000; $turn++) {{ $large_list[] = $turn; }}
$kept = [];
for ($turn = 0; $turn < 60; $turn++) {{ $kept[] = {large_call}; }}
"
        );
        let test_folder = TestFolder::create_folder(&format!("memory-{call_index}"));
        test_folder.write_file("main.php", &script_text);
        let mut found_lines = Vec::new();
        let (program_path, _) = test_folder.compile_script(nphp_path, "main.php");
        for (mode_name, script_output) in [
            ("interpreted", test_folder.run_program(nphp_path, &["main.php"])),
            ("compiled", test_folder.run_program(&program_path, &[])),
        ] {
            let output_text = String::from_utf8_lossy(&script_output.stdout).into_owned();
            let read_number = |line_start: &str| -> u64 {
                output_text
                    .lines()
                    .filter_map(|output_line| output_line.strip_prefix(line_start))
                    .next_back()
                    .and_then(|number_text| number_text.trim().trim_end_matches(" kB").parse().ok())
                    .unwrap_or_else(|| {
                        panic!("{whole_call} ({mode_name}): no {line_start}\n{output_text}")
                    })
            };
            let counted_kib = read_number("counted: ") / 1024;
            // The program's own pages, read from its file, are no memory of
            // the script: how many a kernel maps at once differs, and a
            // build without optimization has 20 MiB of them.
            let held_kib = read_number("VmHWM:").saturating_sub(read_number("RssFile:"));
            // A string that grew was copied: both copies are held a moment.
            if held_kib > 2 * counted_kib + UNCOUNTED_KIB {
                found_lines.push(format!(
                    "memory that isn't counted ({mode_name}): {whole_call} holds {held_kib} KiB and counts {counted_kib}"
                ));
            }
        }
        found_lines
    })
    .concat()
}

/// All the checks, of every extension of a workspace; what is wrong.
fn check_every_extension(nphp_path: &Path, workspace_folder: &Path) -> Vec<String> {
    let mut found_lines = Vec::new();
    for checked_extension in list_checked_extensions(nphp_path, workspace_folder) {
        assert!(
            !checked_extension.function_names.is_empty(),
            "no function found"
        );
        let probed_calls = probe_calls(nphp_path, &checked_extension);
        for function_name in &checked_extension.function_names {
            assert!(
                probed_calls
                    .whole_calls
                    .iter()
                    .any(|whole_call| whole_call.starts_with(function_name.as_str())),
                "no call of {function_name} runs whole"
            );
        }
        let page_text = write_check_page(&checked_extension, &probed_calls);
        found_lines.extend(check_same_output(nphp_path, &page_text, &probed_calls));
        found_lines.extend(check_request_ends(nphp_path, &page_text));
        found_lines.extend(check_counted_memory(nphp_path, &probed_calls));
    }
    found_lines
}

#[test]
fn keeps_every_rule() {
    let found_lines = check_every_extension(find_tested_nphp(), &find_workspace_folder());
    assert!(found_lines.is_empty(), "{}", found_lines.join("\n"));
}

fn copy_folder(source_folder: &Path, copied_folder: &Path) {
    std::fs::create_dir_all(copied_folder).expect("a folder");
    for folder_entry in std::fs::read_dir(source_folder).expect("a folder to copy") {
        let source_path = folder_entry.expect("a file").path();
        let copied_path = copied_folder.join(source_path.file_name().expect("its name"));
        if source_path.is_dir() {
            copy_folder(&source_path, &copied_path);
        } else {
            std::fs::copy(&source_path, &copied_path).expect("the copy");
        }
    }
}

/// A copy of nphp whose test extension breaks each rule only a run shows,
/// and whose build lets it: the checks above find each.
#[test]
#[ignore = "builds another nphp"]
fn finds_broken_rules() {
    let copied_folder = find_target_folder().join("broken-extension/source");
    let _ = std::fs::remove_dir_all(&copied_folder);
    let workspace_folder = find_workspace_folder();
    copy_folder(
        &workspace_folder.join("crates"),
        &copied_folder.join("crates"),
    );
    for file_name in ["Cargo.toml", "Cargo.lock"] {
        std::fs::copy(
            workspace_folder.join(file_name),
            copied_folder.join(file_name),
        )
        .expect("the copy");
    }
    let replace_text = |file_name: &str, old_text: &str, new_text: &str| {
        let file_path = copied_folder.join("crates").join(file_name);
        let file_text = std::fs::read_to_string(&file_path).expect("the file");
        assert!(file_text.contains(old_text), "{file_name}: {old_text}");
        std::fs::write(&file_path, file_text.replacen(old_text, new_text, 1)).expect("the change");
    };
    // The build finds the same with its own checks, and would stop.
    replace_text(
        "nphp/build_extensions.rs",
        "        unlisted_lines.is_empty(),",
        "        unlisted_lines.is_empty() || php_name == \"probe\",",
    );
    let probe_source = "extensions/test-probe/src/lib.rs";
    replace_text(
        probe_source,
        "use nphp_extension::{\n",
        "#[cfg(not(nphp_runtime))]\nextern crate alloc;\n\nuse nphp_extension::{\n",
    );
    // What it keeps is seen by the next request, and its memory isn't
    // nphp's: in interpreter mode only, as the piece of a compiled program
    // has no writable place and no allocator, whatever a check says
    // (`finds_writable_place` in extension_interface_test.rs).
    replace_text(
        probe_source,
        "    keep_given_text(&mut function_call)?;\n",
        "    keep_given_text(&mut function_call)?;
    #[cfg(not(nphp_runtime))]
    {
        use core::sync::atomic::{AtomicU32, Ordering};
        static CALL_COUNT: AtomicU32 = AtomicU32::new(0);
        let call_count = CALL_COUNT.fetch_add(1, Ordering::Relaxed);
        if text_bytes == b\"12\" && call_count > 200 {
            return Ok(function_call.create_text(b\"another request\")?.into());
        }
        core::mem::forget(alloc::vec![1_u8; text_bytes.len()]);
    }\n",
    );
    // Not the same in both modes.
    replace_text(
        probe_source,
        "    let times_count = function_call.read_integer(1);\n",
        "    let times_count = function_call.read_integer(1) + cfg!(nphp_runtime) as i64;\n",
    );
    let nphp_path = build_nphp(&copied_folder, &copied_folder.with_file_name("target"));
    let found_text = check_every_extension(&nphp_path, &copied_folder).join("\n");
    for expected_text in [
        "not the same in both modes (ini_set('probe.separator', '1');)",
        "a request sees one before it (nphp serve)",
        "memory that isn't counted (interpreted): probe_repeat(",
    ] {
        assert!(
            found_text.contains(expected_text),
            "{expected_text}:\n{found_text}"
        );
    }
}
