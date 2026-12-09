//! The comparison with PHP (epic 12, story 8): Script 1 run by `php -n`
//! and by nphp in each of its modes, 5 rounds per mode, PHP then nphp in
//! each round. Each mode must win at least 4 of the 5 rounds (less time
//! and less memory than PHP in that round), and over the 5 rounds take on
//! average at most 80% (interpreter mode) or 50% (compiler mode) of PHP's
//! time and at most 25% of its memory.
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

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const ROUND_COUNT: usize = 5;
const MIN_ROUND_WINS: usize = 4;
const MAX_MEMORY_PERCENT: f64 = 25.0;

unsafe extern "C" {
    fn ptrace(trace_request: i32, ...) -> i64;
    fn waitpid(process_id: i32, wait_status: *mut i32, wait_options: i32) -> i32;
}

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
    let mut peak_memory = None;
    let exit_status = loop {
        let mut wait_status = 0;
        let waited_id = unsafe { waitpid(process_id, &mut wait_status, 0) };
        assert_eq!(waited_id, process_id, "waitpid failed");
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
            unsafe { ptrace(PTRACE_SETOPTIONS, process_id, 0usize, PTRACE_O_TRACEEXIT) };
        } else {
            resume_signal = stop_signal;
        }
        unsafe { ptrace(PTRACE_CONT, process_id, 0usize, resume_signal as usize) };
    };
    let run_time = start_time.elapsed();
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

/// Script 1 prints one whole number from 10,000,000 to 100,000,000.
fn check_script_one_output(run_name: &str, run_output: &str) {
    let sum_value: i64 = run_output
        .trim_end()
        .parse()
        .unwrap_or_else(|_| panic!("{run_name} printed {run_output:?}"));
    assert!(
        (10_000_000..=100_000_000).contains(&sum_value),
        "{run_name} printed {sum_value}"
    );
}

fn find_php_binary() -> PathBuf {
    PathBuf::from(std::env::var("PHP_BINARY").unwrap_or_else(|_| "php".to_string()))
}

fn find_script_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparison/script1")
}

/// Runs the rounds of one mode and checks its rules; gives its report.
fn compare_mode(
    mode_name: &str,
    nphp_program: &Path,
    nphp_arguments: &[&str],
    max_time_percent: f64,
) -> String {
    let php_binary = find_php_binary();
    let script_folder = find_script_folder();
    let mut report_text = format!("{mode_name}:\n");
    let mut round_wins = 0;
    let (mut php_time_total, mut nphp_time_total) = (0.0, 0.0);
    let (mut php_memory_total, mut nphp_memory_total) = (0.0, 0.0);
    for round_number in 1..=ROUND_COUNT {
        let php_measure = measure_run(&php_binary, &["-n", "loop_sum.php"], &script_folder);
        check_script_one_output("php -n", &php_measure.run_output);
        let nphp_measure = measure_run(nphp_program, nphp_arguments, &script_folder);
        check_script_one_output(mode_name, &nphp_measure.run_output);
        let is_won = nphp_measure.run_time < php_measure.run_time
            && nphp_measure.peak_memory < php_measure.peak_memory;
        round_wins += usize::from(is_won);
        php_time_total += php_measure.run_time.as_secs_f64();
        nphp_time_total += nphp_measure.run_time.as_secs_f64();
        php_memory_total += php_measure.peak_memory as f64;
        nphp_memory_total += nphp_measure.peak_memory as f64;
        report_text.push_str(&format!(
            "  round {round_number}: php {:.3} s {} KiB, nphp {:.3} s {} KiB: {}\n",
            php_measure.run_time.as_secs_f64(),
            php_measure.peak_memory,
            nphp_measure.run_time.as_secs_f64(),
            nphp_measure.peak_memory,
            if is_won { "won" } else { "lost" },
        ));
    }
    let time_percent = 100.0 * nphp_time_total / php_time_total;
    let memory_percent = 100.0 * nphp_memory_total / php_memory_total;
    report_text.push_str(&format!(
        "  rounds won: {round_wins} of {ROUND_COUNT} (at least {MIN_ROUND_WINS})\n\
         \x20 average time: {:.3} s against {:.3} s, {time_percent:.1}% (at most {max_time_percent}%)\n\
         \x20 average memory: {:.0} KiB against {:.0} KiB, {memory_percent:.1}% (at most {MAX_MEMORY_PERCENT}%)\n",
        nphp_time_total / ROUND_COUNT as f64,
        php_time_total / ROUND_COUNT as f64,
        nphp_memory_total / ROUND_COUNT as f64,
        php_memory_total / ROUND_COUNT as f64,
    ));
    println!("{report_text}");
    assert!(round_wins >= MIN_ROUND_WINS, "{report_text}");
    assert!(time_percent <= max_time_percent, "{report_text}");
    assert!(memory_percent <= MAX_MEMORY_PERCENT, "{report_text}");
    report_text
}

#[test]
#[ignore = "times programs: run with --ignored, in the comparison image"]
fn compare_script_one_with_php() {
    let php_version = Command::new(find_php_binary())
        .args(["-n", "-r", "echo PHP_VERSION;"])
        .output()
        .expect("PHP runs");
    println!(
        "PHP {} (php -n: no OPcache, no JIT)\n",
        String::from_utf8_lossy(&php_version.stdout)
    );
    let nphp_binary = Path::new(env!("CARGO_BIN_EXE_nphp"));
    compare_mode("interpreter mode", nphp_binary, &["loop_sum.php"], 80.0);
    let program_folder =
        std::env::temp_dir().join(format!("nphp-comparison-{}", std::process::id()));
    std::fs::create_dir_all(&program_folder).expect("a folder");
    let program_path = program_folder.join("loop_sum");
    let compile_output = Command::new(nphp_binary)
        .current_dir(find_script_folder())
        .args(["compile", "loop_sum.php", "-o"])
        .arg(&program_path)
        .output()
        .expect("nphp runs");
    assert_eq!(
        compile_output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&compile_output.stderr)
    );
    compare_mode("compiler mode", &program_path, &[], 50.0);
    let _ = std::fs::remove_dir_all(&program_folder);
}
