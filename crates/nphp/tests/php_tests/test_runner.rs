//! The runner of PHP's own tests (epic 17, story 1): it reads a `.phpt`
//! file as PHP's own runner (`run-tests.php` of PHP 8.5.13) reads it,
//! runs it with PHP and with nphp in both modes as that runner runs it
//! (the same settings, environment, input and time limit), and judges
//! each output as it judges it. A test ends as one of four
//! ([`TestOutcome`]); a run of nphp that hangs or crashes is also a
//! finding for the rule that no script can crash or hang nphp.
//!
//! What a test needs that only PHP has, PHP gives: it runs each test's
//! `--SKIPIF--` and `--CLEAN--`, and `comparison/php_tests/match_output.php`
//! matches an output against an `--EXPECTF--` or an `--EXPECTREGEX--`
//! with PHP's regular expressions.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The tag of php-src the tests come from.
pub const TEST_TAG_NAME: &str = "php-8.5.13";
/// How nphp starts the line that says it refuses a script.
pub const REFUSAL_TEXT: &str = "nphp: not supported:";
/// How nphp starts the line that says it refuses a setting's value.
pub const SETTING_REFUSAL_TEXT: &str = "nphp: error: the setting ";

/// What a test ends as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TestOutcome {
    /// PHP 8.5.13 passes it, and nphp does in both modes.
    BothPass,
    /// PHP passes it, and nphp prints something else in a mode.
    NphpDiffers,
    /// PHP passes it, and nphp says `not supported` in a mode.
    NphpRefuses,
    /// PHP itself skips it or fails it, or it needs what PHP's command
    /// line doesn't run (a web request, phpdbg, other tests).
    LeftOut,
}

impl TestOutcome {
    /// The outcome's word in the lists of outcomes.
    pub fn describe_outcome(self) -> &'static str {
        match self {
            TestOutcome::BothPass => "passes",
            TestOutcome::NphpDiffers => "differs",
            TestOutcome::NphpRefuses => "refused",
            TestOutcome::LeftOut => "left out",
        }
    }
}

/// How one test ended.
#[derive(Clone, Debug)]
pub struct TestReport {
    /// Its path below the folder of tests, for example
    /// `Zend/tests/add_001.phpt`.
    pub test_name: String,
    pub test_outcome: TestOutcome,
    /// Why, in a few words (empty when it passes).
    pub detail_text: String,
    /// A run of nphp that hung or crashed, if one did.
    pub finding_text: Option<String>,
}

/// One `.phpt` file, read.
pub struct PhpTest {
    test_path: PathBuf,
    section_map: BTreeMap<String, Vec<u8>>,
}

impl PhpTest {
    /// Reads a test as PHP's runner does (`TestFile` in run-tests.php):
    /// an error for what it refuses (it calls such a test "borked").
    pub fn read_test(test_path: &Path) -> Result<PhpTest, String> {
        let file_bytes = std::fs::read(test_path)
            .map_err(|read_error| format!("can't read it: {read_error}"))?;
        let mut line_items = file_bytes.split_inclusive(|&file_byte| file_byte == b'\n');
        if !line_items
            .next()
            .is_some_and(|first_line| first_line.starts_with(b"--TEST--"))
        {
            return Err("tests must start with --TEST--".to_string());
        }
        let mut section_map = BTreeMap::from([("TEST".to_string(), Vec::new())]);
        let mut section_name = "TEST".to_string();
        let (mut is_file_section, mut is_section_done) = (false, false);
        for line_bytes in line_items {
            if let Some(new_name) = find_section_name(line_bytes) {
                if section_map
                    .get(&new_name)
                    .is_some_and(|section_bytes| !section_bytes.is_empty())
                {
                    return Err(format!("duplicated {new_name} section"));
                }
                if !ALLOWED_SECTION_ITEMS.contains(&new_name.as_str()) {
                    return Err(format!("Unknown section \"{new_name}\""));
                }
                section_map.insert(new_name.clone(), Vec::new());
                is_file_section = matches!(new_name.as_str(), "FILE" | "FILEEOF" | "FILE_EXTERNAL");
                is_section_done = false;
                section_name = new_name;
                continue;
            }
            if !is_section_done && let Some(section_bytes) = section_map.get_mut(&section_name) {
                section_bytes.extend_from_slice(line_bytes);
            }
            if is_file_section && is_done_line(line_bytes) {
                is_section_done = true;
            }
        }
        let mut php_test = PhpTest {
            test_path: test_path.to_path_buf(),
            section_map,
        };
        php_test.check_sections()?;
        Ok(php_test)
    }

    /// Whether the test has the section, even an empty one.
    pub fn has_section(&self, section_name: &str) -> bool {
        self.section_map.contains_key(section_name)
    }

    /// Whether the section is there and not empty (nor `0`, which PHP's
    /// `empty()` counts as empty).
    pub fn is_section_filled(&self, section_name: &str) -> bool {
        self.section_map
            .get(section_name)
            .is_some_and(|section_bytes| !section_bytes.is_empty() && section_bytes != b"0")
    }

    /// The section's bytes; nothing when it isn't there.
    pub fn read_section(&self, section_name: &str) -> &[u8] {
        self.section_map
            .get(section_name)
            .map_or(&[], |section_bytes| section_bytes.as_slice())
    }

    /// Whether running it needs a web request (`isCGI()` in run-tests.php).
    pub fn is_needing_request(&self) -> bool {
        self.has_section("CGI")
            || [
                "GET",
                "POST",
                "GZIP_POST",
                "DEFLATE_POST",
                "POST_RAW",
                "PUT",
                "COOKIE",
                "EXPECTHEADERS",
            ]
            .iter()
            .any(|section_name| self.is_section_filled(section_name))
    }

    /// What PHP's runner checks after reading (`validateAndProcess`).
    fn check_sections(&mut self) -> Result<(), String> {
        if self.has_section("REDIRECTTEST") {
            return Ok(());
        }
        let file_count = ["FILE", "FILEEOF", "FILE_EXTERNAL"]
            .iter()
            .filter(|section_name| self.has_section(section_name))
            .count();
        if !self.has_section("PHPDBG") && file_count != 1 {
            return Err("missing section --FILE--".to_string());
        }
        if let Some(mut file_bytes) = self.section_map.remove("FILEEOF") {
            while file_bytes
                .last()
                .is_some_and(|&last_byte| matches!(last_byte, b'\r' | b'\n'))
            {
                file_bytes.pop();
            }
            self.section_map.insert("FILE".to_string(), file_bytes);
        }
        for section_prefix in ["FILE", "EXPECT", "EXPECTF", "EXPECTREGEX"] {
            let external_name = format!("{section_prefix}_EXTERNAL");
            if let Some(name_bytes) = self.section_map.get(&external_name) {
                let file_name = String::from_utf8_lossy(name_bytes).replace("..", "");
                let external_path = self.find_folder().join(file_name.trim());
                let external_bytes = std::fs::read(&external_path).map_err(|_| {
                    format!(
                        "could not load --{external_name}-- {}",
                        external_path.display()
                    )
                })?;
                self.section_map
                    .insert(section_prefix.to_string(), external_bytes);
            }
        }
        let expect_count = ["EXPECT", "EXPECTF", "EXPECTREGEX"]
            .iter()
            .filter(|section_name| self.has_section(section_name))
            .count();
        if expect_count != 1 {
            return Err("missing section --EXPECT--, --EXPECTF-- or --EXPECTREGEX--".to_string());
        }
        Ok(())
    }

    /// The folder the test is in.
    fn find_folder(&self) -> PathBuf {
        self.test_path
            .parent()
            .map_or_else(PathBuf::new, Path::to_path_buf)
    }

    /// The path of a file the runner writes beside the test: `foo.phpt`
    /// gives `foo.<file_ending>` (run-tests.php's names: `php`,
    /// `skip.php`, `clean.php`).
    fn find_side_path(&self, file_ending: &str) -> PathBuf {
        let file_name = self
            .test_path
            .file_name()
            .map(|file_name| file_name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let base_name = file_name.strip_suffix("phpt").unwrap_or(&file_name);
        self.find_folder().join(format!("{base_name}{file_ending}"))
    }
}

/// Runs tests and judges them.
pub struct TestRunner {
    php_binary: PathBuf,
    nphp_binary: PathBuf,
    matcher_path: PathBuf,
    test_root: PathBuf,
    run_limit: Duration,
    /// The extensions `php -n` has, in lower case (`php -n -m`).
    extension_items: Vec<String>,
    /// The settings of [`DEFAULT_SETTING_ITEMS`] nphp takes: it refuses
    /// a value of a setting it can't change yet, and runs with PHP's
    /// built-in value of those it is not given.
    nphp_setting_items: Vec<&'static str>,
}

impl TestRunner {
    /// A runner of the tests below `test_root`, each run of a program
    /// stopped after `run_limit`.
    pub fn create_runner(
        php_binary: &Path,
        nphp_binary: &Path,
        test_root: &Path,
        run_limit: Duration,
    ) -> TestRunner {
        let module_output = Command::new(php_binary)
            .args(["-n", "-m"])
            .output()
            .unwrap_or_else(|run_error| panic!("{}: {run_error}", php_binary.display()));
        let extension_items = String::from_utf8_lossy(&module_output.stdout)
            .lines()
            .map(str::trim)
            .filter(|module_line| !module_line.is_empty() && !module_line.starts_with('['))
            .map(|module_line| match module_line {
                "Zend OPcache" => "opcache".to_string(),
                _ => module_line.to_lowercase(),
            })
            .collect();
        let probe_path =
            std::env::temp_dir().join(format!("nphp-setting-probe-{}.php", std::process::id()));
        let _ = std::fs::write(&probe_path, "<?php\n");
        let nphp_setting_items = DEFAULT_SETTING_ITEMS
            .iter()
            .copied()
            .filter(|setting_text| {
                Command::new(nphp_binary)
                    .args(["-n", "-d", setting_text])
                    .arg(&probe_path)
                    .output()
                    .is_ok_and(|probe_output| probe_output.status.success())
            })
            .collect();
        let _ = std::fs::remove_file(&probe_path);
        TestRunner {
            php_binary: php_binary.to_path_buf(),
            nphp_binary: nphp_binary.to_path_buf(),
            matcher_path: Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../comparison/php_tests/match_output.php"),
            test_root: test_root.to_path_buf(),
            run_limit,
            extension_items,
            nphp_setting_items,
        }
    }

    /// The settings PHP's runner gives every test that nphp doesn't take
    /// yet (it runs with PHP's built-in value of them).
    pub fn list_dropped_settings(&self) -> Vec<&'static str> {
        DEFAULT_SETTING_ITEMS
            .iter()
            .copied()
            .filter(|setting_text| !self.nphp_setting_items.contains(setting_text))
            .collect()
    }

    /// Runs one test with PHP, then with nphp in both modes, and says how
    /// it ended. It leaves nothing beside the test but what the test's
    /// own code leaves (and its `--CLEAN--` removes).
    pub fn judge_test(&self, test_path: &Path) -> TestReport {
        let test_name = test_path
            .strip_prefix(&self.test_root)
            .unwrap_or(test_path)
            .to_string_lossy()
            .into_owned();
        let mut finding_text = None;
        let (test_outcome, detail_text) = match PhpTest::read_test(test_path) {
            Ok(php_test) => self.judge_read_test(&php_test, &mut finding_text),
            Err(read_error) => (
                TestOutcome::LeftOut,
                format!("PHP's runner refuses it: {read_error}"),
            ),
        };
        TestReport {
            test_name,
            test_outcome,
            detail_text,
            finding_text,
        }
    }

    fn judge_read_test(
        &self,
        php_test: &PhpTest,
        finding_text: &mut Option<String>,
    ) -> (TestOutcome, String) {
        let left_out = |detail_text: &str| (TestOutcome::LeftOut, detail_text.to_string());
        if php_test.has_section("REDIRECTTEST") {
            return left_out("it runs other tests (--REDIRECTTEST--)");
        }
        if php_test.is_needing_request() {
            return left_out("it needs a web request (php-cgi)");
        }
        if php_test.has_section("PHPDBG") {
            return left_out("it needs phpdbg");
        }
        if php_test.has_section("XFAIL") {
            return left_out("PHP expects to fail it (--XFAIL--)");
        }
        if php_test.has_section("FLAKY") {
            return left_out("PHP says it may fail (--FLAKY--)");
        }
        let missing_items: Vec<String> =
            String::from_utf8_lossy(php_test.read_section("EXTENSIONS"))
                .split(['\n', '\r'])
                .map(str::trim)
                .filter(|extension_name| {
                    !extension_name.is_empty()
                        && !self
                            .extension_items
                            .iter()
                            .any(|loaded_name| loaded_name == extension_name)
                })
                .map(str::to_string)
                .collect();
        if !missing_items.is_empty() {
            return left_out(&format!("php -n has no {}", missing_items.join(", ")));
        }
        let run_setup = match self.prepare_run(php_test) {
            Ok(run_setup) => run_setup,
            Err(skip_text) => return left_out(&skip_text),
        };
        if php_test.is_section_filled("SKIPIF") {
            let skip_path = php_test.find_side_path("skip.php");
            let _ = std::fs::write(&skip_path, php_test.read_section("SKIPIF"));
            let mut skip_command =
                self.create_php_command(&run_setup, &run_setup.default_setting_items);
            skip_command
                .args([
                    "-q",
                    "-d",
                    "display_errors=1",
                    "-d",
                    "display_startup_errors=0",
                ])
                .arg(&skip_path);
            for request_name in [
                "REQUEST_METHOD",
                "QUERY_STRING",
                "PATH_TRANSLATED",
                "SCRIPT_FILENAME",
            ] {
                skip_command.env_remove(request_name);
            }
            let skip_run = self.run_program(skip_command, None, CaptureMode::OutputAndErrors);
            let _ = std::fs::remove_file(&skip_path);
            let skip_text =
                String::from_utf8_lossy(trim_bytes(&skip_run.output_bytes)).into_owned();
            let skip_word = skip_text
                .get(..5)
                .unwrap_or(&skip_text)
                .to_ascii_lowercase();
            if skip_run.run_end == RunEnd::TimedOut {
                return left_out("its --SKIPIF-- runs past the time limit under PHP");
            }
            if skip_word.starts_with("skip") {
                return left_out(&format!(
                    "PHP skips it: {}",
                    skip_text.get(4..).unwrap_or("").trim()
                ));
            }
            if skip_word == "xfail" || skip_word == "flaky" {
                return left_out(&format!("its --SKIPIF-- says {skip_word}"));
            }
            if !skip_text.is_empty()
                && !skip_word.starts_with("info")
                && !skip_word.starts_with("warn")
                && !skip_text.starts_with("nocache")
            {
                return left_out("its --SKIPIF-- prints something else than skip");
            }
        }
        let script_path = php_test.find_side_path("php");
        let _ = std::fs::write(&script_path, php_test.read_section("FILE"));
        let mode_items = self.run_each_mode(php_test, &run_setup, &script_path);
        let _ = std::fs::remove_file(&script_path);
        let Some(mode_items) = mode_items else {
            return left_out("PHP fails it");
        };
        let mut refusal_text = None;
        let mut differing_items = Vec::new();
        for (mode_name, mode_result) in [
            ("interpreter", &mode_items[0]),
            ("compiler", &mode_items[1]),
        ] {
            match mode_result {
                ModeResult::OutputMatches => {}
                ModeResult::NphpRefuses(line_text) => {
                    refusal_text.get_or_insert_with(|| line_text.clone());
                }
                ModeResult::OutputDiffers => differing_items.push(format!("{mode_name} mode")),
                ModeResult::RunHangs | ModeResult::RunCrashes(_) => {
                    let what_text = match mode_result {
                        ModeResult::RunCrashes(signal_number) => {
                            format!("crashes with signal {signal_number}")
                        }
                        _ => format!("runs past {:?}", self.run_limit),
                    };
                    let mode_finding = format!("nphp {what_text} in {mode_name} mode");
                    *finding_text = Some(match finding_text.take() {
                        Some(earlier_text) => format!("{earlier_text}; {mode_finding}"),
                        None => mode_finding,
                    });
                    differing_items.push(format!("{mode_name} mode ({what_text})"));
                }
            }
        }
        match refusal_text {
            Some(line_text) => (TestOutcome::NphpRefuses, line_text),
            None if differing_items.is_empty() => (TestOutcome::BothPass, String::new()),
            None => (TestOutcome::NphpDiffers, differing_items.join(", ")),
        }
    }

    /// Runs the test's script with PHP; when PHP passes it, with nphp in
    /// each mode. `None` when PHP fails it.
    fn run_each_mode(
        &self,
        php_test: &PhpTest,
        run_setup: &RunSetup,
        script_path: &Path,
    ) -> Option<[ModeResult; 2]> {
        let capture_mode = find_capture_mode(php_test);
        let input_bytes = php_test
            .has_section("STDIN")
            .then(|| php_test.read_section("STDIN"));
        let mut php_command = self.create_php_command(run_setup, &run_setup.setting_items);
        php_command.arg("-f").arg(script_path);
        if php_test.has_section("ARGS") {
            php_command
                .arg("--")
                .args(String::from_utf8_lossy(php_test.read_section("ARGS")).split_whitespace());
        }
        let php_run = self.run_program(php_command, input_bytes, capture_mode);
        self.clean_after(php_test, run_setup);
        let php_output = normalize_output(&php_run.output_bytes);
        if !matches!(php_run.run_end, RunEnd::ExitedWith(_))
            || !self.is_output_matching(php_test, &php_output, None)
        {
            return None;
        }
        if php_test.has_section("ARGS") {
            let refusal_text = format!("{REFUSAL_TEXT} arguments to a script (--ARGS--)");
            return Some([
                ModeResult::NphpRefuses(refusal_text.clone()),
                ModeResult::NphpRefuses(refusal_text),
            ]);
        }

        let mut interpreter_command = self.create_nphp_command(run_setup, false);
        interpreter_command.arg(script_path);
        let interpreter_run = self.run_program(interpreter_command, input_bytes, capture_mode);
        self.clean_after(php_test, run_setup);
        let interpreter_result = self.judge_mode_run(php_test, &interpreter_run, &php_output);

        let program_path = php_test.find_side_path("nphp-program");
        let mut compile_command = self.create_nphp_command(run_setup, true);
        compile_command
            .arg(script_path)
            .arg("-o")
            .arg(&program_path);
        let compile_run = self.run_program(compile_command, None, CaptureMode::OutputAndErrors);
        let compiler_result = if compile_run.run_end == RunEnd::ExitedWith(0) {
            let mut program_command = Command::new(&program_path);
            self.give_environment(&mut program_command, run_setup);
            let program_run = self.run_program(program_command, input_bytes, capture_mode);
            self.clean_after(php_test, run_setup);
            self.judge_mode_run(php_test, &program_run, &php_output)
        } else {
            // A file nphp refuses before it runs: what compiling prints is
            // what a user sees.
            self.judge_mode_run(php_test, &compile_run, &php_output)
        };
        let _ = std::fs::remove_file(&program_path);
        Some([interpreter_result, compiler_result])
    }

    fn judge_mode_run(
        &self,
        php_test: &PhpTest,
        mode_run: &RunResult,
        php_output: &[u8],
    ) -> ModeResult {
        match mode_run.run_end {
            RunEnd::TimedOut => return ModeResult::RunHangs,
            RunEnd::StoppedBy(signal_number) => return ModeResult::RunCrashes(signal_number),
            RunEnd::ExitedWith(_) => {}
        }
        let mode_output = normalize_output(&mode_run.output_bytes);
        if let Some(line_text) = String::from_utf8_lossy(&mode_output)
            .lines()
            .find(|output_line| {
                output_line.starts_with(REFUSAL_TEXT)
                    || (output_line.starts_with(SETTING_REFUSAL_TEXT)
                        && output_line.contains("is not supported by nphp yet"))
            })
        {
            return ModeResult::NphpRefuses(line_text.to_string());
        }
        if self.is_output_matching(php_test, &mode_output, Some(php_output)) {
            ModeResult::OutputMatches
        } else {
            ModeResult::OutputDiffers
        }
    }

    /// Whether an output (trimmed, `\n` for each line end) is what the
    /// test expects. An output that is PHP's own, which matched, matches.
    fn is_output_matching(
        &self,
        php_test: &PhpTest,
        output_bytes: &[u8],
        php_output: Option<&[u8]>,
    ) -> bool {
        if php_output == Some(output_bytes) {
            return true;
        }
        if php_test.has_section("EXPECT") {
            return normalize_output(php_test.read_section("EXPECT")) == output_bytes;
        }
        let wanted_kind = if php_test.has_section("EXPECTF") {
            "EXPECTF"
        } else {
            "EXPECTREGEX"
        };
        let wanted_path = php_test.find_side_path("nphp-wanted");
        let output_path = php_test.find_side_path("nphp-output");
        let _ = std::fs::write(
            &wanted_path,
            normalize_output(php_test.read_section(wanted_kind)),
        );
        let _ = std::fs::write(&output_path, output_bytes);
        let mut match_command = Command::new(&self.php_binary);
        match_command
            .arg("-n")
            .arg(&self.matcher_path)
            .arg(wanted_kind)
            .arg(&wanted_path)
            .arg(&output_path);
        let match_run = self.run_program(match_command, None, CaptureMode::OutputAndErrors);
        let _ = std::fs::remove_file(&wanted_path);
        let _ = std::fs::remove_file(&output_path);
        match_run.run_end == RunEnd::ExitedWith(0)
    }

    /// Runs the test's `--CLEAN--` with PHP, as PHP's runner does after
    /// the test, so each run starts as the first did.
    fn clean_after(&self, php_test: &PhpTest, run_setup: &RunSetup) {
        if !php_test.is_section_filled("CLEAN") {
            return;
        }
        let clean_path = php_test.find_side_path("clean.php");
        let _ = std::fs::write(&clean_path, trim_bytes(php_test.read_section("CLEAN")));
        let mut clean_command =
            self.create_php_command(run_setup, &run_setup.default_setting_items);
        clean_command.arg("-q").arg(&clean_path);
        self.run_program(clean_command, None, CaptureMode::OutputAndErrors);
        let _ = std::fs::remove_file(&clean_path);
    }

    /// The settings and the environment of a test's runs; an error (why
    /// PHP's runner skips it) for an `{ENV:...}` with no such variable.
    fn prepare_run(&self, php_test: &PhpTest) -> Result<RunSetup, String> {
        let test_folder = php_test.find_folder().to_string_lossy().into_owned();
        let script_path = php_test
            .find_side_path("php")
            .to_string_lossy()
            .into_owned();
        let mut default_setting_items = Vec::new();
        for setting_text in DEFAULT_SETTING_ITEMS {
            put_setting(&mut default_setting_items, setting_text);
        }
        let mut setting_items = default_setting_items.clone();
        let mut nphp_setting_items = Vec::new();
        for setting_text in &self.nphp_setting_items {
            put_setting(&mut nphp_setting_items, setting_text);
        }
        let setting_text = String::from_utf8_lossy(php_test.read_section("INI"))
            .replace("{PWD}", &test_folder)
            .replace("{TMP}", &std::env::temp_dir().to_string_lossy());
        for setting_line in setting_text.split(['\n', '\r']) {
            let setting_line = replace_environment_words(&replace_mail_words(setting_line))?;
            put_setting(&mut setting_items, &setting_line);
            put_setting(&mut nphp_setting_items, &setting_line);
        }
        // What PHP's runner gives every test's run.
        let mut variable_items: Vec<(String, String)> = [
            ("REDIRECT_STATUS", "1"),
            ("QUERY_STRING", ""),
            ("PATH_TRANSLATED", script_path.as_str()),
            ("SCRIPT_FILENAME", script_path.as_str()),
            ("REQUEST_METHOD", "GET"),
            ("CONTENT_TYPE", ""),
            ("CONTENT_LENGTH", ""),
            ("TZ", ""),
            ("HTTP_COOKIE", ""),
            ("SKIP_ONLINE_TESTS", "1"),
            ("SKIP_SLOW_TESTS", "1"),
        ]
        .iter()
        .map(|(variable_name, variable_value)| {
            (variable_name.to_string(), variable_value.to_string())
        })
        .collect();
        variable_items.push((
            "TEST_PHP_EXECUTABLE".to_string(),
            self.php_binary.to_string_lossy().into_owned(),
        ));
        let environment_text =
            String::from_utf8_lossy(php_test.read_section("ENV")).replace("{PWD}", &test_folder);
        for environment_line in environment_text.split('\n') {
            if let Some((variable_name, variable_value)) = environment_line.trim().split_once('=')
                && !variable_name.is_empty()
            {
                variable_items.push((variable_name.to_string(), variable_value.to_string()));
            }
        }
        Ok(RunSetup {
            default_setting_items,
            setting_items,
            nphp_setting_items,
            variable_items,
        })
    }

    fn create_php_command(
        &self,
        run_setup: &RunSetup,
        setting_items: &[(String, String)],
    ) -> Command {
        let mut php_command = Command::new(&self.php_binary);
        php_command.arg("-n").current_dir(&self.test_root);
        give_settings(&mut php_command, setting_items);
        self.give_environment(&mut php_command, run_setup);
        php_command
    }

    /// nphp with the test's settings: `nphp compile` when `is_compiling`
    /// (a compiled program has the settings it was compiled with).
    fn create_nphp_command(&self, run_setup: &RunSetup, is_compiling: bool) -> Command {
        let mut nphp_command = Command::new(&self.nphp_binary);
        if is_compiling {
            nphp_command.arg("compile");
        }
        nphp_command.arg("-n");
        give_settings(&mut nphp_command, &run_setup.nphp_setting_items);
        self.give_environment(&mut nphp_command, run_setup);
        nphp_command
    }

    fn give_environment(&self, command: &mut Command, run_setup: &RunSetup) {
        command.current_dir(&self.test_root);
        for (variable_name, variable_value) in &run_setup.variable_items {
            command.env(variable_name, variable_value);
        }
    }

    /// Runs a program within the time limit, its output and errors in one
    /// stream in the order it wrote them (as `2>&1` gives them).
    fn run_program(
        &self,
        mut command: Command,
        input_bytes: Option<&[u8]>,
        capture_mode: CaptureMode,
    ) -> RunResult {
        let failed_run = |error_text: String| RunResult {
            output_bytes: error_text.into_bytes(),
            run_end: RunEnd::ExitedWith(-1),
        };
        let (output_reader, output_writer) = match std::io::pipe() {
            Ok(pipe_ends) => pipe_ends,
            Err(pipe_error) => return failed_run(format!("no pipe: {pipe_error}")),
        };
        let error_writer = match capture_mode {
            CaptureMode::OutputAndErrors => output_writer.try_clone().ok().map(Stdio::from),
            _ => None,
        };
        match capture_mode {
            CaptureMode::OutputAndErrors => {
                command.stdout(output_writer);
                command.stderr(error_writer.unwrap_or_else(Stdio::null));
            }
            CaptureMode::OutputOnly => {
                command.stdout(output_writer).stderr(Stdio::null());
            }
            CaptureMode::ErrorsOnly => {
                command.stderr(output_writer).stdout(Stdio::null());
            }
        }
        command
            .stdin(if input_bytes.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .process_group(0);
        let spawn_result = command.spawn();
        // The command holds the pipe's writing ends: without them, the
        // reading ends when the program (and what it started) does.
        drop(command);
        let mut child_process = match spawn_result {
            Ok(child_process) => child_process,
            Err(spawn_error) => return failed_run(format!("can't start it: {spawn_error}")),
        };
        if let (Some(input_bytes), Some(mut input_pipe)) = (input_bytes, child_process.stdin.take())
        {
            let input_bytes = input_bytes.to_vec();
            std::thread::spawn(move || {
                let _ = input_pipe.write_all(&input_bytes);
            });
        }
        let (bytes_sender, bytes_receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = bytes_sender.send(read_output_capped(output_reader));
        });
        let start_time = Instant::now();
        let run_end = loop {
            match child_process.try_wait() {
                Ok(Some(exit_status)) => {
                    break match (exit_status.code(), exit_status.signal()) {
                        (Some(exit_code), _) => RunEnd::ExitedWith(exit_code),
                        (None, Some(signal_number)) => RunEnd::StoppedBy(signal_number),
                        (None, None) => RunEnd::ExitedWith(-1),
                    };
                }
                Ok(None) if start_time.elapsed() <= self.run_limit => {
                    std::thread::sleep(WAIT_STEP);
                }
                _ => {
                    stop_process_group(child_process.id());
                    let _ = child_process.kill();
                    let _ = child_process.wait();
                    break RunEnd::TimedOut;
                }
            }
        };
        let output_bytes = bytes_receiver
            .recv_timeout(Duration::from_millis(200))
            .unwrap_or_else(|_| {
                // What the program started holds the output open: stop it.
                stop_process_group(child_process.id());
                bytes_receiver
                    .recv_timeout(Duration::from_secs(2))
                    .unwrap_or_default()
            });
        RunResult {
            output_bytes,
            run_end,
        }
    }
}

/// The sections PHP's runner knows (`ALLOWED_SECTIONS` in run-tests.php).
const ALLOWED_SECTION_ITEMS: &[&str] = &[
    "TEST",
    "EXPECT",
    "EXPECTF",
    "EXPECTREGEX",
    "EXPECTREGEX_EXTERNAL",
    "EXPECT_EXTERNAL",
    "EXPECTF_EXTERNAL",
    "EXPECTHEADERS",
    "POST",
    "POST_RAW",
    "GZIP_POST",
    "DEFLATE_POST",
    "PUT",
    "GET",
    "COOKIE",
    "ARGS",
    "FILE",
    "FILEEOF",
    "FILE_EXTERNAL",
    "REDIRECTTEST",
    "CAPTURE_STDIO",
    "STDIN",
    "CGI",
    "PHPDBG",
    "INI",
    "ENV",
    "EXTENSIONS",
    "SKIPIF",
    "XFAIL",
    "XLEAK",
    "CLEAN",
    "CREDITS",
    "DESCRIPTION",
    "CONFLICTS",
    "WHITESPACE_SENSITIVE",
    "FLAKY",
];

/// The settings PHP's runner gives every test (`$ini_overwrites` in
/// run-tests.php; `error_reporting` is `E_ALL`).
const DEFAULT_SETTING_ITEMS: &[&str] = &[
    "output_handler=",
    "open_basedir=",
    "disable_functions=",
    "output_buffering=Off",
    "error_reporting=32767",
    "fatal_error_backtraces=Off",
    "display_errors=1",
    "display_startup_errors=1",
    "log_errors=0",
    "html_errors=0",
    "track_errors=0",
    "report_zend_debug=0",
    "docref_root=",
    "docref_ext=.html",
    "error_prepend_string=",
    "error_append_string=",
    "auto_prepend_file=",
    "auto_append_file=",
    "ignore_repeated_errors=0",
    "precision=14",
    "serialize_precision=-1",
    "memory_limit=128M",
    "opcache.fast_shutdown=0",
    "opcache.file_update_protection=0",
    "opcache.revalidate_freq=0",
    "opcache.jit_hot_loop=1",
    "opcache.jit_hot_func=1",
    "opcache.jit_hot_return=1",
    "opcache.jit_hot_side_exit=1",
    "opcache.jit_max_root_traces=100000",
    "opcache.jit_max_side_traces=100000",
    "opcache.jit_max_exit_counters=100000",
    "opcache.protect_memory=1",
    "zend.assertions=1",
    "zend.exception_ignore_args=0",
    "zend.exception_string_param_max_len=15",
    "short_open_tag=0",
    "date.timezone=UTC",
];

/// How often a wait looks whether the program ended.
const WAIT_STEP: Duration = Duration::from_millis(2);

/// The most of a program's output kept: a test that prints without end
/// fills no memory (the rest is read and dropped).
const OUTPUT_LIMIT: usize = 16 * 1024 * 1024;

/// The settings and environment of a test's runs.
struct RunSetup {
    /// PHP's runner's settings only, for `--SKIPIF--` and `--CLEAN--`.
    default_setting_items: Vec<(String, String)>,
    /// Those with the test's `--INI--`.
    setting_items: Vec<(String, String)>,
    /// The same for nphp: what it takes of PHP's runner's settings, with
    /// all of the test's `--INI--`.
    nphp_setting_items: Vec<(String, String)>,
    variable_items: Vec<(String, String)>,
}

/// Which of a program's streams a test looks at (`--CAPTURE_STDIO--`).
#[derive(Clone, Copy)]
enum CaptureMode {
    OutputAndErrors,
    OutputOnly,
    ErrorsOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunEnd {
    ExitedWith(i32),
    StoppedBy(i32),
    TimedOut,
}

struct RunResult {
    output_bytes: Vec<u8>,
    run_end: RunEnd,
}

/// How one of nphp's modes did on a test PHP passes.
enum ModeResult {
    OutputMatches,
    NphpRefuses(String),
    OutputDiffers,
    RunHangs,
    RunCrashes(i32),
}

/// The section a line starts (`^--([_A-Z]+)--`), if it starts one.
fn find_section_name(line_bytes: &[u8]) -> Option<String> {
    let name_bytes = line_bytes.strip_prefix(b"--")?;
    let name_length = name_bytes
        .iter()
        .take_while(|&&name_byte| name_byte == b'_' || name_byte.is_ascii_uppercase())
        .count();
    (name_length > 0 && name_bytes[name_length..].starts_with(b"--"))
        .then(|| String::from_utf8_lossy(&name_bytes[..name_length]).into_owned())
}

/// Whether a line is `===DONE===`, with nothing but blanks after it.
fn is_done_line(line_bytes: &[u8]) -> bool {
    line_bytes
        .strip_prefix(b"===DONE===")
        .is_some_and(|rest_bytes| rest_bytes.iter().all(u8::is_ascii_whitespace))
}

/// PHP's `trim()`: no blanks, line ends, NUL or vertical tab at either end.
fn trim_bytes(text_bytes: &[u8]) -> &[u8] {
    let is_trimmed = |text_byte: &u8| matches!(text_byte, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start_index = text_bytes
        .iter()
        .position(|text_byte| !is_trimmed(text_byte));
    let end_index = text_bytes
        .iter()
        .rposition(|text_byte| !is_trimmed(text_byte));
    match (start_index, end_index) {
        (Some(start_index), Some(end_index)) => &text_bytes[start_index..=end_index],
        _ => &[],
    }
}

/// An output or an expected text as PHP's runner compares them: trimmed,
/// with `\n` for each `\r\n`.
fn normalize_output(text_bytes: &[u8]) -> Vec<u8> {
    let trimmed_bytes = trim_bytes(text_bytes);
    let mut normal_bytes = Vec::with_capacity(trimmed_bytes.len());
    let mut byte_index = 0;
    while byte_index < trimmed_bytes.len() {
        if trimmed_bytes[byte_index..].starts_with(b"\r\n") {
            byte_index += 1;
        }
        normal_bytes.push(trimmed_bytes[byte_index]);
        byte_index += 1;
    }
    normal_bytes
}

/// Gives a setting its value, where it is when it is there already (as
/// PHP's runner's array of settings does); a line with no `=` is nothing.
fn put_setting(setting_items: &mut Vec<(String, String)>, setting_line: &str) {
    let Some((setting_name, setting_value)) = setting_line.split_once('=') else {
        return;
    };
    let (setting_name, setting_value) = (setting_name.trim(), setting_value.trim());
    let is_repeated = matches!(setting_name, "extension" | "zend_extension");
    match setting_items
        .iter_mut()
        .find(|(known_name, _)| known_name == setting_name)
    {
        Some(known_setting) if !is_repeated => known_setting.1 = setting_value.to_string(),
        _ => setting_items.push((setting_name.to_string(), setting_value.to_string())),
    }
}

fn give_settings(command: &mut Command, setting_items: &[(String, String)]) {
    for (setting_name, setting_value) in setting_items {
        command
            .arg("-d")
            .arg(format!("{setting_name}={setting_value}"));
    }
}

/// `{MAIL:file}` in a setting: a command that writes the mail to the file.
fn replace_mail_words(setting_line: &str) -> String {
    match setting_line.find("{MAIL:") {
        Some(word_start) => match setting_line[word_start..].find('}') {
            Some(word_length) => format!(
                "{}tee {} >/dev/null{}",
                &setting_line[..word_start],
                &setting_line[word_start + 6..word_start + word_length],
                &setting_line[word_start + word_length + 1..]
            ),
            None => setting_line.to_string(),
        },
        None => setting_line.to_string(),
    }
}

/// `{ENV:NAME}` in a setting: the variable's value; an error when it
/// isn't set.
fn replace_environment_words(setting_line: &str) -> Result<String, String> {
    let mut replaced_text = setting_line.to_string();
    while let Some(word_start) = replaced_text.find("{ENV:") {
        let Some(word_length) = replaced_text[word_start..].find('}') else {
            break;
        };
        let variable_name = replaced_text[word_start + 5..word_start + word_length].to_string();
        let variable_value = std::env::var(&variable_name).map_err(|_| {
            format!("PHP skips it: Environment variable {variable_name} is not set")
        })?;
        replaced_text.replace_range(word_start..word_start + word_length + 1, &variable_value);
    }
    Ok(replaced_text)
}

fn find_capture_mode(php_test: &PhpTest) -> CaptureMode {
    if !php_test.has_section("CAPTURE_STDIO") {
        return CaptureMode::OutputAndErrors;
    }
    let capture_text =
        String::from_utf8_lossy(php_test.read_section("CAPTURE_STDIO")).to_uppercase();
    match (
        capture_text.contains("STDOUT"),
        capture_text.contains("STDERR"),
    ) {
        (true, false) => CaptureMode::OutputOnly,
        (false, true) => CaptureMode::ErrorsOnly,
        _ => CaptureMode::OutputAndErrors,
    }
}

/// Reads a pipe to its end, keeping at most [`OUTPUT_LIMIT`] bytes.
fn read_output_capped(mut output_reader: impl Read) -> Vec<u8> {
    let mut output_bytes = Vec::new();
    let mut chunk_bytes = [0; 65536];
    loop {
        match output_reader.read(&mut chunk_bytes) {
            Ok(0) | Err(_) => return output_bytes,
            Ok(read_count) => {
                let kept_count = read_count.min(OUTPUT_LIMIT.saturating_sub(output_bytes.len()));
                output_bytes.extend_from_slice(&chunk_bytes[..kept_count]);
            }
        }
    }
}

/// Stops every process of a group (a program and what it started).
fn stop_process_group(group_id: u32) {
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{group_id}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}
