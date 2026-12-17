//! The comparison with PHP (epic 12, story 8; epic 13, story 7; epic 14,
//! story 5): Scripts 1, 3 and 4 run by `php -n` and by nphp in each of its
//! modes, 3 rounds
//! per script and mode, PHP then nphp in each round. Only the averages
//! decide: over the 3 rounds nphp takes at most 80% (interpreter mode) or
//! 50% (compiler mode) of PHP's time, and at most 25% of its memory.
//! Script 3's and Script 4's output is PHP's, byte for byte, in every
//! round; Script 1's
//! is a whole number in its range (it adds up random numbers). The time
//! to compile is not counted. Every round is printed, with the averages
//! and each limit.
//!
//! Time is the whole process, from start to end; memory is its peak
//! resident memory (`VmHWM`, read just before it exits). Both are
//! measured from outside the process, the same way for PHP and nphp.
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

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const ROUND_COUNT: usize = 3;
const MAX_MEMORY_PERCENT: f64 = 25.0;

unsafe extern "C" {
    fn ptrace(trace_request: i32, ...) -> i64;
    fn waitpid(process_id: i32, wait_status: *mut i32, wait_options: i32) -> i32;
    fn kill(process_id: i32, signal_number: i32) -> i32;
}

const KILL_SIGNAL: i32 = 9;
/// How long one measured run may take: past it, the program is stopped
/// and the test fails with its name. PHP's run of Script 4 takes about
/// 9 seconds on an Intel i5-10400, nphp's up to 36.
const MEASURED_RUN_LIMIT: Duration = Duration::from_secs(600);

const PTRACE_TRACEME: i32 = 0;
const PTRACE_CONT: i32 = 7;
const PTRACE_SETOPTIONS: i32 = 0x4200;
const PTRACE_O_TRACEEXIT: i64 = 0x40;
const PTRACE_EVENT_EXIT: i32 = 6;
const SIGTRAP_SIGNAL: i32 = 5;

/// One run: its time, its peak memory in KiB, what it printed.
struct RunMeasure {
    run_time: Duration,
    peak_memory: i64,
    run_output: String,
}

/// Runs `program_path` with `argument_items` in `working_folder`, and
/// measures it.
///
/// The peak memory is the process's own `VmHWM`, read when it is about to
/// exit (ptrace's exit event stops it there). The parent's `wait4` would
/// give a peak that counts the memory of the process that started it, from
/// before `exec`: a floor of a few MiB that would hide nphp's own number.
fn measure_run(program_path: &Path, argument_items: &[&str], working_folder: &Path) -> RunMeasure {
    let mut run_command = Command::new(program_path);
    run_command
        .args(argument_items)
        .current_dir(working_folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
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
    let start_time = Instant::now();
    let mut child_process = run_command
        .spawn()
        .unwrap_or_else(|spawn_error| panic!("{}: {spawn_error}", program_path.display()));
    let process_id = child_process.id() as i32;
    let mut output_pipe = child_process.stdout.take().expect("its output");
    // Its output is read on a thread, so a full pipe never blocks it.
    let output_thread = std::thread::spawn(move || {
        let mut run_output = String::new();
        output_pipe
            .read_to_string(&mut run_output)
            .expect("reads its output");
        run_output
    });
    // A watch stops the program past its time limit; the wait below
    // then ends (it doesn't look at the clock itself, so the time
    // measured is the program's own).
    let (end_sender, end_receiver) = std::sync::mpsc::channel::<()>();
    let watch_thread = std::thread::spawn(move || {
        let is_late = end_receiver.recv_timeout(MEASURED_RUN_LIMIT).is_err();
        if is_late {
            unsafe { kill(process_id, KILL_SIGNAL) };
        }
        is_late
    });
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
    let run_time = start_time.elapsed();
    let _ = end_sender.send(());
    let is_late = watch_thread.join().unwrap_or(false);
    assert!(
        !is_late,
        "{program_text} ran past its time limit of {MEASURED_RUN_LIMIT:?}, and was stopped"
    );
    // waitpid reaped it; this only lets std know (it gives an error).
    let _ = child_process.wait();
    let run_output = output_thread.join().expect("its output");
    assert_eq!(
        exit_status,
        0,
        "{} {argument_items:?} did not exit with 0",
        program_path.display()
    );
    RunMeasure {
        run_time,
        peak_memory: peak_memory.expect("the stop at exit"),
        run_output,
    }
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

/// A script in the comparison.
struct ComparedScript {
    script_label: &'static str,
    /// Its folder, under `comparison/`.
    folder_name: &'static str,
    file_name: &'static str,
    /// Whether nphp's output must be PHP's, byte for byte (not for a
    /// script with random numbers).
    is_output_fixed: bool,
}

/// Script 1 prints one whole number from 25,000,000 to 250,000,000.
fn check_script_one_output(run_name: &str, run_output: &str) {
    let sum_value: i64 = run_output
        .trim_end()
        .parse()
        .unwrap_or_else(|_| panic!("{run_name} printed {run_output:?}"));
    assert!(
        (25_000_000..=250_000_000).contains(&sum_value),
        "{run_name} printed {sum_value}"
    );
}

fn find_php_binary() -> PathBuf {
    PathBuf::from(std::env::var("PHP_BINARY").unwrap_or_else(|_| "php".to_string()))
}

fn find_script_folder(compared_script: &ComparedScript) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../comparison")
        .join(compared_script.folder_name)
}

/// Whether a limit is met, for the report.
fn describe_limit(is_met: bool) -> &'static str {
    if is_met { "met" } else { "NOT MET" }
}

/// Runs the rounds of one script in one mode; gives its report, and the
/// limits it does not meet.
fn compare_mode(
    compared_script: &ComparedScript,
    mode_name: &str,
    nphp_command: (&Path, &[&str]),
    max_time_percent: f64,
) -> (String, Vec<String>) {
    let (nphp_program, nphp_arguments) = nphp_command;
    let php_binary = find_php_binary();
    let script_folder = find_script_folder(compared_script);
    let run_label = format!("{} in {mode_name}", compared_script.script_label);
    let mut report_text = format!("{run_label}:\n");
    let (mut php_time_total, mut nphp_time_total) = (0.0, 0.0);
    let (mut php_memory_total, mut nphp_memory_total) = (0.0, 0.0);
    for round_number in 1..=ROUND_COUNT {
        let php_measure = measure_run(
            &php_binary,
            &["-n", compared_script.file_name],
            &script_folder,
        );
        let nphp_measure = measure_run(nphp_program, nphp_arguments, &script_folder);
        if compared_script.is_output_fixed {
            assert_eq!(
                nphp_measure.run_output, php_measure.run_output,
                "{run_label}, round {round_number}: not what PHP printed"
            );
        } else {
            check_script_one_output("php -n", &php_measure.run_output);
            check_script_one_output(&run_label, &nphp_measure.run_output);
        }
        php_time_total += php_measure.run_time.as_secs_f64();
        nphp_time_total += nphp_measure.run_time.as_secs_f64();
        php_memory_total += php_measure.peak_memory as f64;
        nphp_memory_total += nphp_measure.peak_memory as f64;
        report_text.push_str(&format!(
            "  round {round_number}: php {:.2} ms {} KiB, nphp {:.2} ms {} KiB\n",
            1000.0 * php_measure.run_time.as_secs_f64(),
            php_measure.peak_memory,
            1000.0 * nphp_measure.run_time.as_secs_f64(),
            nphp_measure.peak_memory,
        ));
    }
    let time_percent = 100.0 * nphp_time_total / php_time_total;
    let memory_percent = 100.0 * nphp_memory_total / php_memory_total;
    let is_time_met = time_percent <= max_time_percent;
    let is_memory_met = memory_percent <= MAX_MEMORY_PERCENT;
    report_text.push_str(&format!(
        "  average time: {:.2} ms against {:.2} ms, {time_percent:.1}% (at most {max_time_percent}%): {}\n\
         \x20 average memory: {:.0} KiB against {:.0} KiB, {memory_percent:.1}% (at most {MAX_MEMORY_PERCENT}%): {}\n",
        1000.0 * nphp_time_total / ROUND_COUNT as f64,
        1000.0 * php_time_total / ROUND_COUNT as f64,
        describe_limit(is_time_met),
        nphp_memory_total / ROUND_COUNT as f64,
        php_memory_total / ROUND_COUNT as f64,
        describe_limit(is_memory_met),
    ));
    println!("{report_text}");
    let mut failure_items = Vec::new();
    if !is_time_met {
        failure_items.push(format!("{run_label}: time {time_percent:.1}%"));
    }
    if !is_memory_met {
        failure_items.push(format!("{run_label}: memory {memory_percent:.1}%"));
    }
    (report_text, failure_items)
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
    let program_folder =
        std::env::temp_dir().join(format!("nphp-comparison-{}", std::process::id()));
    std::fs::create_dir_all(&program_folder).expect("a folder");
    let mut failure_items = Vec::new();
    for compared_script in [
        ComparedScript {
            script_label: "Script 1",
            folder_name: "script1",
            file_name: "loop_sum.php",
            is_output_fixed: false,
        },
        ComparedScript {
            script_label: "Script 3",
            folder_name: "script3",
            file_name: "loop_types.php",
            is_output_fixed: true,
        },
        ComparedScript {
            script_label: "Script 4",
            folder_name: "script4",
            file_name: "call_function.php",
            is_output_fixed: true,
        },
    ] {
        let (_, mode_failures) = compare_mode(
            &compared_script,
            "interpreter mode",
            (nphp_binary, &["-n", compared_script.file_name]),
            80.0,
        );
        failure_items.extend(mode_failures);
        // Compiled before the rounds: the time to compile is not counted.
        let program_path = program_folder.join(compared_script.folder_name);
        let compile_output = Command::new(nphp_binary)
            .current_dir(find_script_folder(&compared_script))
            .args(["compile", "-n", compared_script.file_name, "-o"])
            .arg(&program_path)
            .output_within_limit()
            .expect("nphp runs");
        assert_eq!(
            compile_output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&compile_output.stderr)
        );
        // Its root is the script's folder: PHP's messages name the files
        // there.
        let script_folder = find_script_folder(&compared_script);
        let script_folder_text = script_folder.to_str().expect("utf-8");
        let (_, mode_failures) = compare_mode(
            &compared_script,
            "compiler mode",
            (&program_path, &["--root", script_folder_text]),
            50.0,
        );
        failure_items.extend(mode_failures);
    }
    let _ = std::fs::remove_dir_all(&program_folder);
    assert!(
        failure_items.is_empty(),
        "limits not met:\n{}",
        failure_items.join("\n")
    );
}
