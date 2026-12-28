//! The comparison with PHP: `comparison/script-epic-12.php` (everything
//! epic 12 built but `include`), `comparison/script-epic-12-include.php`
//! (`include`, on 100 files, each once), `comparison/script-epic-13.php`
//! (everything epic 13 built: floats, strings, comparisons, `if`, `while`),
//! `comparison/script-epic-14.php` (everything epic 14 built: functions,
//! `return`, functions that call themselves),
//! `comparison/script-epic-15.php` (everything epic 15 built but
//! `include`: names, constants, `eval`, `__FILE__`),
//! `comparison/script-epic-16.php` (everything epic 16 built: PHP's
//! messages, the functions a script sets for them and for the end,
//! settings, and the limits on memory and time),
//! `comparison/script-epic-17.php` (everything epic 17 built: the other
//! operators, ways to give a value, strings, casts and statements),
//! `comparison/script-epic-18.php` (what epic 18 has built of arrays),
//! `comparison/script-epic-19.php` (default values, and arguments given by
//! name, to functions found by their names too),
//! `comparison/script-epic-20.php` (what epic 20 built so far: the
//! functions on numbers),
//! `comparison/script-epic-21.php` (what epic 21 built so far: the
//! functions that look into an array),
//! `comparison/script-epic-34.php` (the functions of the extension
//! `ctype`) and
//! `comparison/script-overall.php` (some of what each epic built), run
//! by `php -n` and by nphp in both of its modes, in 3 rounds. Each round
//! times PHP once, then each mode, then runs each of them once more, not
//! timed, for its memory and what it prints. Only the averages decide:
//! over the 3 rounds nphp takes at most 50% of PHP's time and 20% of its
//! memory in interpreter mode, 25% and 10% in compiler mode: the standard
//! of each part (`dev-docs/08-benchmarks.md`), for every script since Dec 22,
//! 2026. The script of `include` may take 70% of the time in interpreter
//! mode and 30% in compiler mode ([`INCLUDE_LIMITS`]), as the owner set
//! for `eval` and `include`, with the same memory; `eval` is in
//! `script-epic-15.php`, among other parts, which has the others' limits.
//!
//! An `include` takes far longer than a loop of numbers, and so does
//! output: they could hide a slow loop. So `include` has a script of its
//! own, and an epic's script is measured again without its output
//! ([`ScriptPart`]), with the same limits.
//!
//! The scripts use random numbers, so what they print differs from run to
//! run. Each counts its totals in two ways, which must agree, prints as
//! many lines as under PHP, leaving out PHP's messages (how many are shown
//! can depend on what `rand()` picked), and ends with what PHP ends with
//! after its totals ([`check_totals`]). The time to compile is
//! not counted.
//!
//! Time is the whole process, from start to end; memory is its peak
//! resident memory (`VmHWM`, read just before it exits). Both are
//! measured from outside the process, the same way for PHP and nphp, and
//! as `comparison/compare_parts.py` measures a part.
//!
//! What a timed run prints goes to `/dev/null`. `php -n` buffers no output:
//! it makes one write for each `echo`. Into a pipe this test reads, those
//! writes took most of PHP's time for a script that prints megabytes, and
//! hid nphp's own time.
//!
//! It times programs, so it runs only when asked, in the comparison image
//! (CI does this on every pull request) or on any Linux machine with PHP:
//!
//! ```text
//! cargo test --release --test php_comparison_test -- --ignored --nocapture
//! ```
//!
//! `PHP_BINARY` names another PHP than the `php` in PATH.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const ROUND_COUNT: usize = 3;
/// The limits of every script but the one of `include`.
const SCRIPT_LIMITS: ScriptLimits = ScriptLimits {
    interpreter_time_percent: 50.0,
    interpreter_memory_percent: 20.0,
    compiler_time_percent: 25.0,
    compiler_memory_percent: 10.0,
};
/// The limits of `script-epic-12-include.php`: more time, as much memory.
const INCLUDE_LIMITS: ScriptLimits = ScriptLimits {
    interpreter_time_percent: 70.0,
    compiler_time_percent: 30.0,
    ..SCRIPT_LIMITS
};

unsafe extern "C" {
    fn ptrace(trace_request: i32, ...) -> i64;
    fn waitpid(process_id: i32, wait_status: *mut i32, wait_options: i32) -> i32;
    fn kill(process_id: i32, signal_number: i32) -> i32;
}

const KILL_SIGNAL: i32 = 9;
/// How long one measured run may take: past it, the program is stopped
/// and the test fails with its name. PHP's longest run takes
/// about 23 seconds on an Intel i5-10400.
const MEASURED_RUN_LIMIT: Duration = Duration::from_secs(600);

const PTRACE_TRACEME: i32 = 0;
const PTRACE_CONT: i32 = 7;
const PTRACE_SETOPTIONS: i32 = 0x4200;
const PTRACE_O_TRACEEXIT: i64 = 0x40;
const PTRACE_EVENT_EXIT: i32 = 6;
const SIGTRAP_SIGNAL: i32 = 5;

/// What one round measures of a program: its time in one run, its peak
/// memory in KiB in another.
struct RunMeasure {
    run_time: Duration,
    peak_memory: i64,
}

/// The time of the whole process of one run of `program_path` with
/// `argument_items` in `working_folder`. It prints to `/dev/null`, and is
/// not traced: a traced process stops at each signal it gets.
fn measure_time(program_path: &Path, argument_items: &[&str], working_folder: &Path) -> Duration {
    let program_text = format!("{} {argument_items:?}", program_path.display());
    let mut run_command = Command::new(program_path);
    run_command
        .args(argument_items)
        .current_dir(working_folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    let start_time = Instant::now();
    let mut child_process = run_command
        .spawn()
        .unwrap_or_else(|spawn_error| panic!("{program_text}: {spawn_error}"));
    let run_watch = RunWatch::start_watch(child_process.id() as i32);
    let exit_status = child_process.wait().expect("its end");
    let run_time = start_time.elapsed();
    run_watch.check_end(&program_text);
    assert!(exit_status.success(), "{program_text}: {exit_status}");
    run_time
}

/// Stops a program past its time limit; the wait for it then ends. That
/// wait doesn't look at the clock itself, so the time measured is the
/// program's own.
struct RunWatch {
    end_sender: std::sync::mpsc::Sender<()>,
    watch_thread: std::thread::JoinHandle<bool>,
}

impl RunWatch {
    fn start_watch(process_id: i32) -> RunWatch {
        let (end_sender, end_receiver) = std::sync::mpsc::channel::<()>();
        let watch_thread = std::thread::spawn(move || {
            let is_late = end_receiver.recv_timeout(MEASURED_RUN_LIMIT).is_err();
            if is_late {
                unsafe { kill(process_id, KILL_SIGNAL) };
            }
            is_late
        });
        RunWatch {
            end_sender,
            watch_thread,
        }
    }

    /// Ends the watch of a program that ended; fails when it was stopped.
    fn check_end(self, program_text: &str) {
        let _ = self.end_sender.send(());
        let is_late = self.watch_thread.join().unwrap_or(false);
        assert!(
            !is_late,
            "{program_text} ran past its time limit of {MEASURED_RUN_LIMIT:?}, and was stopped"
        );
    }
}

/// Runs `program_path` with `argument_items` in `working_folder`, not
/// timed: its peak memory in KiB, and what it printed, which goes through
/// the file `output_path` (PHP takes several times as long into a pipe).
///
/// The peak memory is the process's own `VmHWM`, read when it is about to
/// exit (ptrace's exit event stops it there). The parent's `wait4` would
/// give a peak that counts the memory of the process that started it, from
/// before `exec`: a floor of a few MiB that would hide nphp's own number.
fn read_run(
    program_path: &Path,
    argument_items: &[&str],
    working_folder: &Path,
    output_path: &Path,
) -> (i64, Vec<u8>) {
    let output_file = std::fs::File::create(output_path).expect("its output's file");
    let mut run_command = Command::new(program_path);
    run_command
        .args(argument_items)
        .current_dir(working_folder)
        .stdin(Stdio::null())
        .stdout(output_file)
        .stderr(Stdio::inherit());
    // The child asks to be traced: it stops at its exec.
    unsafe {
        run_command.pre_exec(|| {
            if ptrace(PTRACE_TRACEME, 0i32, 0usize, 0usize) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child_process = run_command
        .spawn()
        .unwrap_or_else(|spawn_error| panic!("{}: {spawn_error}", program_path.display()));
    let process_id = child_process.id() as i32;
    let run_watch = RunWatch::start_watch(process_id);
    let program_text = format!("{} {argument_items:?}", program_path.display());
    let check_trace = |trace_result: i64, trace_name: &str| {
        if trace_result < 0 {
            panic!(
                "{program_text}: {trace_name} failed: {}",
                std::io::Error::last_os_error()
            );
        }
    };
    let mut peak_memory = None;
    let exit_status = loop {
        let mut wait_status = 0;
        let waited_id = unsafe { waitpid(process_id, &mut wait_status, 0) };
        assert_eq!(
            waited_id,
            process_id,
            "{program_text}: waitpid failed: {}",
            std::io::Error::last_os_error()
        );
        let is_stopped = wait_status & 0xFF == 0x7F;
        if !is_stopped {
            break wait_status;
        }
        let stop_signal = (wait_status >> 8) & 0xFF;
        let mut resume_signal = 0;
        if stop_signal == SIGTRAP_SIGNAL && wait_status >> 16 == PTRACE_EVENT_EXIT {
            peak_memory = Some(read_peak_memory(process_id));
        } else if stop_signal == SIGTRAP_SIGNAL && peak_memory.is_none() {
            // The stop at exec: ask for the stop at exit too.
            check_trace(
                unsafe { ptrace(PTRACE_SETOPTIONS, process_id, 0usize, PTRACE_O_TRACEEXIT) },
                "ptrace(PTRACE_SETOPTIONS)",
            );
        } else {
            resume_signal = stop_signal;
        }
        check_trace(
            unsafe { ptrace(PTRACE_CONT, process_id, 0usize, resume_signal as usize) },
            "ptrace(PTRACE_CONT)",
        );
    };
    run_watch.check_end(&program_text);
    // waitpid reaped it; this only lets std know (it gives an error).
    let _ = child_process.wait();
    let run_output = std::fs::read(output_path).expect("its output");
    let _ = std::fs::remove_file(output_path);
    assert_eq!(exit_status, 0, "{program_text} did not exit with 0");
    (peak_memory.expect("the stop at exit"), run_output)
}

/// `VmHWM` of a living process, in KiB.
fn read_peak_memory(process_id: i32) -> i64 {
    let status_text =
        std::fs::read_to_string(format!("/proc/{process_id}/status")).expect("its status");
    status_text
        .lines()
        .find_map(|status_line| status_line.strip_prefix("VmHWM:"))
        .and_then(|value_text| value_text.trim().trim_end_matches("kB").trim().parse().ok())
        .expect("VmHWM")
}

/// How many turns the loop of each script has.
const TURN_COUNT: i64 = 1_000_000;
/// How many files the script of `include` includes, each once: what is
/// kept of a file for its next include makes no difference there.
const FILE_COUNT: i64 = 100;

/// How much of a script is measured.
#[derive(Clone, Copy, PartialEq)]
enum ScriptPart {
    WholeScript,
    /// Without the output of its turns.
    OnlyNumbers,
}

/// The text of a script's part: what is left out goes from a comment of
/// the script's to the end of its loop.
fn cut_script(script_text: &str, script_part: ScriptPart) -> String {
    let cut_mark = match script_part {
        ScriptPart::WholeScript => return script_text.to_string(),
        ScriptPart::OnlyNumbers => "    // echo,",
    };
    let cut_start = script_text.find(cut_mark).expect("the part's comment");
    let loop_end = script_text.find("}\n?>\n\ntotals").expect("the loop's end");
    format!("{}{}", &script_text[..cut_start], &script_text[loop_end..])
}

/// The beginnings of PHP's messages: each is a blank line, then one of
/// these, the message and its place, on one line.
const MESSAGE_STARTS: [&str; 4] = ["Deprecated: ", "Notice: ", "Warning: ", "Fatal error: "];

/// Checks a run's totals: every line after `totals` that is made of
/// numbers has the same number twice, and the last of them is the count
/// of turns. Gives how many lines the run printed, leaving out the two
/// lines of each of PHP's messages, and what it printed after its totals
/// (a function for the end, for example), which must be what PHP prints.
fn check_totals(run_name: &str, run_output: &[u8], expected_count: i64) -> (usize, String) {
    let output_text = String::from_utf8_lossy(run_output);
    let (_, total_text) = output_text
        .rsplit_once("\ntotals\n")
        .unwrap_or_else(|| panic!("{run_name} printed no totals"));
    let mut last_total = None;
    let mut end_text = String::new();
    for total_line in total_text.lines() {
        // A total may be a float: the two ways print the same text.
        let total_items: Vec<&str> = total_line.split(' ').collect();
        if !end_text.is_empty()
            || !total_items
                .iter()
                .all(|total_text| total_text.parse::<f64>().is_ok())
        {
            assert!(last_total.is_some(), "{run_name} printed {total_text:?}");
            end_text.push_str(total_line);
            end_text.push('\n');
            continue;
        }
        assert!(
            total_items.iter().all(|total| *total == total_items[0]),
            "{run_name}: two ways of one total differ: {total_line}"
        );
        last_total = total_items[0].parse::<i64>().ok();
    }
    assert_eq!(last_total, Some(expected_count), "{run_name}: the turns");
    let message_count = output_text
        .lines()
        .filter(|output_line| {
            MESSAGE_STARTS
                .iter()
                .any(|message_start| output_line.starts_with(message_start))
        })
        .count();
    (output_text.lines().count() - 2 * message_count, end_text)
}

fn find_php_binary() -> PathBuf {
    PathBuf::from(std::env::var("PHP_BINARY").unwrap_or_else(|_| "php".to_string()))
}

/// Whether a limit is met, for the report.
fn describe_limit(is_met: bool) -> &'static str {
    if is_met { "met" } else { "NOT MET" }
}

/// A mode of nphp's in the comparison: how it runs the script, and the
/// most of PHP's time and memory it may take.
struct ComparedMode<'run> {
    mode_name: &'static str,
    run_program: &'run Path,
    run_arguments: &'run [&'run str],
    max_time_percent: f64,
    max_memory_percent: f64,
}

/// The most of PHP's time and memory a script may take in each mode, as
/// a share of PHP's.
struct ScriptLimits {
    interpreter_time_percent: f64,
    interpreter_memory_percent: f64,
    compiler_time_percent: f64,
    compiler_memory_percent: f64,
}

/// The average time in milliseconds, and memory in KiB.
fn find_average(measure_items: &[RunMeasure]) -> (f64, f64) {
    let run_count = measure_items.len() as f64;
    let time_total: f64 = measure_items
        .iter()
        .map(|run_measure| 1000.0 * run_measure.run_time.as_secs_f64())
        .sum();
    let memory_total: i64 = measure_items
        .iter()
        .map(|run_measure| run_measure.peak_memory)
        .sum();
    (time_total / run_count, memory_total as f64 / run_count)
}

/// Runs the rounds of one script, prints them, and gives the limits that
/// are not met. A round times PHP then each mode, one after the other, and
/// only then reads what each prints and its memory, side by side: nothing
/// else of the test runs beside a timed run.
fn compare_script(
    script_label: &str,
    script_name: &str,
    expected_count: i64,
    script_folder: &Path,
    mode_items: &[ComparedMode],
) -> Vec<String> {
    let php_binary = find_php_binary();
    let php_arguments = ["-n", script_name];
    // PHP first, then the modes.
    let mut program_items: Vec<(&str, &Path, &[&str])> = vec![("php", &php_binary, &php_arguments)];
    program_items.extend(mode_items.iter().map(|compared_mode| {
        (
            compared_mode.mode_name,
            compared_mode.run_program,
            compared_mode.run_arguments,
        )
    }));
    let mut program_measures: Vec<Vec<RunMeasure>> =
        program_items.iter().map(|_| Vec::new()).collect();
    println!("{script_label}:");
    for round_number in 1..=ROUND_COUNT {
        let run_times: Vec<Duration> = program_items
            .iter()
            .map(|(_, run_program, run_arguments)| {
                measure_time(run_program, run_arguments, script_folder)
            })
            .collect();
        let checked_runs: Vec<(i64, (usize, String))> = std::thread::scope(|thread_scope| {
            let check_threads: Vec<_> = program_items
                .iter()
                .map(|(program_name, run_program, run_arguments)| {
                    let output_path = script_folder.join(format!("{program_name}.output"));
                    thread_scope.spawn(move || {
                        let (peak_memory, run_output) =
                            read_run(run_program, run_arguments, script_folder, &output_path);
                        let run_name = format!("{script_label} in {program_name}");
                        let run_totals = check_totals(&run_name, &run_output, expected_count);
                        (peak_memory, run_totals)
                    })
                })
                .collect();
            check_threads
                .into_iter()
                .map(|check_thread| {
                    check_thread
                        .join()
                        .unwrap_or_else(|check_panic| std::panic::resume_unwind(check_panic))
                })
                .collect()
        });
        let (php_lines, php_end) = &checked_runs[0].1;
        let mut round_items = Vec::new();
        for (program_index, (program_name, _, _)) in program_items.iter().enumerate() {
            let (peak_memory, (line_count, end_text)) = &checked_runs[program_index];
            let run_name = format!("{script_label} in {program_name}");
            assert_eq!(line_count, php_lines, "{run_name}: as many lines as PHP");
            assert_eq!(
                end_text, php_end,
                "{run_name}: what PHP prints after its totals"
            );
            let run_time = run_times[program_index];
            round_items.push(format!(
                "{program_name} {:.2} ms {peak_memory} KiB",
                1000.0 * run_time.as_secs_f64()
            ));
            program_measures[program_index].push(RunMeasure {
                run_time,
                peak_memory: *peak_memory,
            });
        }
        println!("  round {round_number}: {}", round_items.join(", "));
    }
    let (php_measures, mode_measures) = program_measures.split_first().expect("PHP's runs");
    let (php_time, php_memory) = find_average(php_measures);
    let mut failure_items = Vec::new();
    for (compared_mode, measure_items) in mode_items.iter().zip(mode_measures) {
        let (nphp_time, nphp_memory) = find_average(measure_items);
        let mode_name = compared_mode.mode_name;
        for (measured_name, nphp_value, php_value, unit_name, max_percent) in [
            (
                "time",
                nphp_time,
                php_time,
                "ms",
                compared_mode.max_time_percent,
            ),
            (
                "memory",
                nphp_memory,
                php_memory,
                "KiB",
                compared_mode.max_memory_percent,
            ),
        ] {
            let used_percent = 100.0 * nphp_value / php_value;
            let is_met = used_percent <= max_percent;
            println!(
                "  {mode_name}, average {measured_name}: {nphp_value:.2} {unit_name} against {php_value:.2} {unit_name}, {used_percent:.1}% (at most {max_percent}%): {}",
                describe_limit(is_met)
            );
            if !is_met {
                failure_items.push(format!(
                    "{script_label} in {mode_name}: {measured_name} {used_percent:.1}%"
                ));
            }
        }
    }
    println!();
    failure_items
}

/// A timed run prints to `/dev/null`, never to a pipe, whose reader's time
/// would count; a run that is read gives all it printed, and its memory.
#[test]
fn time_without_output() {
    let shell_path = Path::new("/bin/sh");
    let root_folder = Path::new("/");
    let null_check = ["-c", "test /proc/self/fd/1 -ef /dev/null"];
    assert!(measure_time(shell_path, &null_check, root_folder) > Duration::ZERO);
    let output_path =
        std::env::temp_dir().join(format!("nphp-comparison-{}.output", std::process::id()));
    let (peak_memory, run_output) = read_run(
        shell_path,
        &["-c", "echo totals"],
        root_folder,
        &output_path,
    );
    assert!(peak_memory > 0);
    assert_eq!(run_output, b"totals\n");
}

#[test]
#[ignore = "times programs: run with --ignored, in the comparison image"]
fn compare_scripts_with_php() {
    let php_version = Command::new(find_php_binary())
        .args(["-n", "-r", "echo PHP_VERSION;"])
        .output_within_limit()
        .expect("PHP runs");
    println!(
        "PHP {} (php -n: no OPcache, no JIT)",
        String::from_utf8_lossy(&php_version.stdout)
    );
    // The shares differ from one processor to another: the log names it.
    let processor_name = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|cpu_text| {
            cpu_text
                .lines()
                .find_map(|cpu_line| cpu_line.strip_prefix("model name"))
                .map(|name_part| name_part.trim_start_matches([' ', '\t', ':']).to_string())
        })
        .unwrap_or_else(|| String::from("unknown"));
    println!("Processor: {processor_name}\n");
    let nphp_binary = Path::new(env!("CARGO_BIN_EXE_nphp"));
    let comparison_folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparison");
    // The scripts and their parts run in a folder of their own.
    let program_folder =
        std::env::temp_dir().join(format!("nphp-comparison-{}", std::process::id()));
    let folder_name = "parts-epic-12-include";
    let include_folder = program_folder.join(folder_name);
    std::fs::create_dir_all(&include_folder).expect("a folder");
    for folder_entry in std::fs::read_dir(comparison_folder.join(folder_name)).expect("files") {
        let source_path = folder_entry.expect("a file").path();
        let file_name = source_path.file_name().expect("a name");
        std::fs::copy(&source_path, include_folder.join(file_name)).expect("a copy");
    }
    let program_folder = program_folder.canonicalize().expect("the folder");
    let folder_text = program_folder.to_str().expect("utf-8");
    let mut failure_items = Vec::new();
    for (source_name, script_part, part_label, script_name, expected_count) in [
        (
            "script-epic-12.php",
            ScriptPart::OnlyNumbers,
            ", only numbers and loops",
            "only-numbers.php",
            TURN_COUNT,
        ),
        (
            "script-epic-12.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-12.php",
            TURN_COUNT,
        ),
        (
            "script-epic-12-include.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-12-include.php",
            FILE_COUNT,
        ),
        (
            "script-epic-13.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-13.php",
            TURN_COUNT,
        ),
        (
            "script-epic-14.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-14.php",
            TURN_COUNT,
        ),
        (
            "script-epic-15.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-15.php",
            TURN_COUNT,
        ),
        (
            "script-epic-16.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-16.php",
            TURN_COUNT,
        ),
        (
            "script-epic-17.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-17.php",
            TURN_COUNT,
        ),
        (
            "script-epic-18.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-18.php",
            TURN_COUNT,
        ),
        (
            "script-epic-19.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-19.php",
            TURN_COUNT,
        ),
        (
            "script-epic-20.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-20.php",
            TURN_COUNT,
        ),
        (
            "script-epic-21.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-21.php",
            TURN_COUNT,
        ),
        (
            "script-epic-34.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-34.php",
            TURN_COUNT,
        ),
        (
            "script-overall.php",
            ScriptPart::WholeScript,
            "",
            "script-overall.php",
            TURN_COUNT,
        ),
    ] {
        let script_text =
            std::fs::read_to_string(comparison_folder.join(source_name)).expect("the script");
        if expected_count == TURN_COUNT {
            // In one loop, or in 10,000 passes over a list of 100 values.
            assert!(
                script_text.contains("$turn_index < 1000000;")
                    || (script_text.contains("$pass_index < 10000;")
                        && script_text.contains("$item_index < 100;")),
                "{source_name}: a million turns"
            );
        }
        std::fs::write(
            program_folder.join(script_name),
            cut_script(&script_text, script_part),
        )
        .expect("the script's part");
        // Compiled before the rounds: the time to compile is not counted.
        let program_path = program_folder.join(script_name.trim_end_matches(".php"));
        let compile_output = Command::new(nphp_binary)
            .current_dir(&program_folder)
            .args(["compile", "-n", script_name, "-o"])
            .arg(&program_path)
            .output_within_limit()
            .expect("nphp runs");
        assert_eq!(
            compile_output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&compile_output.stderr)
        );
        let script_limits = match source_name {
            "script-epic-12-include.php" => &INCLUDE_LIMITS,
            _ => &SCRIPT_LIMITS,
        };
        failure_items.extend(compare_script(
            &format!("{source_name}{part_label}"),
            script_name,
            expected_count,
            &program_folder,
            &[
                ComparedMode {
                    mode_name: "interpreter mode",
                    run_program: nphp_binary,
                    run_arguments: &["-n", script_name],
                    max_time_percent: script_limits.interpreter_time_percent,
                    max_memory_percent: script_limits.interpreter_memory_percent,
                },
                ComparedMode {
                    mode_name: "compiler mode",
                    run_program: &program_path,
                    run_arguments: &["--root", folder_text],
                    max_time_percent: script_limits.compiler_time_percent,
                    max_memory_percent: script_limits.compiler_memory_percent,
                },
            ],
        ));
    }
    let _ = std::fs::remove_dir_all(&program_folder);
    assert!(
        failure_items.is_empty(),
        "limits not met:\n{}",
        failure_items.join("\n")
    );
}
