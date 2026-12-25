//! What the tests share: a time limit on every program they start, so a
//! program that hangs fails its test, with its name, instead of holding
//! the test (and CI) for hours.
#![allow(dead_code)]

use std::io::Read;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

/// How long a program a test starts may run: past it, it is stopped and
/// the test fails. Far more than any test's program needs (the
/// comparison with PHP, whose scripts run longer, has its own).
pub const RUN_TIME_LIMIT: Duration = Duration::from_secs(600);

/// How often a wait looks whether the program ended.
const WAIT_STEP: Duration = Duration::from_millis(2);

/// [`Command::output`], with a time limit.
pub trait RunLimit {
    /// Runs the command as `output()` does (no input, its output and
    /// errors kept), within [`RUN_TIME_LIMIT`].
    fn output_within_limit(&mut self) -> std::io::Result<Output>;
    /// The same, within `run_limit`.
    fn output_within(&mut self, run_limit: Duration) -> std::io::Result<Output>;
}

impl RunLimit for Command {
    fn output_within_limit(&mut self) -> std::io::Result<Output> {
        self.output_within(RUN_TIME_LIMIT)
    }

    fn output_within(&mut self, run_limit: Duration) -> std::io::Result<Output> {
        let command_text = format!("{self:?}");
        match output_before_limit(self, run_limit)? {
            Some(run_output) => Ok(run_output),
            None => {
                panic!("{command_text} ran past its time limit of {run_limit:?}, and was stopped")
            }
        }
    }
}

/// Starts `command`. A program file a test just wrote may be held open for
/// a moment by a process another thread of the tests is starting, and Linux
/// doesn't run it until then: it is tried again, for up to a second.
fn start_when_free(command: &mut Command) -> std::io::Result<std::process::Child> {
    for _ in 0..100 {
        match command.spawn() {
            Err(start_error) if start_error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(10));
            }
            start_result => return start_result,
        }
    }
    command.spawn()
}

/// Runs `command` as `output()` does, within `run_limit`: `None` when it
/// ran past it (it is stopped then).
pub fn output_before_limit(
    command: &mut Command,
    run_limit: Duration,
) -> std::io::Result<Option<Output>> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child_process = start_when_free(command)?;
    // Read on threads, so a full pipe never blocks the program.
    let output_thread = read_pipe_whole(child_process.stdout.take());
    let error_thread = read_pipe_whole(child_process.stderr.take());
    let exit_status = wait_before_limit(&mut child_process, run_limit)?;
    let (output_bytes, error_bytes) = (
        output_thread.join().unwrap_or_default(),
        error_thread.join().unwrap_or_default(),
    );
    Ok(exit_status.map(|exit_status| Output {
        status: exit_status,
        stdout: output_bytes,
        stderr: error_bytes,
    }))
}

/// Waits for `child_process` to end, at most `run_limit`: `None` when it
/// ran past it (it is stopped then).
pub fn wait_before_limit(
    child_process: &mut Child,
    run_limit: Duration,
) -> std::io::Result<Option<ExitStatus>> {
    let start_time = Instant::now();
    loop {
        if let Some(exit_status) = child_process.try_wait()? {
            return Ok(Some(exit_status));
        }
        if start_time.elapsed() > run_limit {
            let _ = child_process.kill();
            let _ = child_process.wait();
            return Ok(None);
        }
        std::thread::sleep(WAIT_STEP);
    }
}

/// Waits for `child_process` to end, at most `run_limit`: past it, it is
/// stopped and the test fails, naming `command_text`.
pub fn wait_within(
    child_process: &mut Child,
    run_limit: Duration,
    command_text: &str,
) -> ExitStatus {
    match wait_before_limit(child_process, run_limit) {
        Ok(Some(exit_status)) => exit_status,
        Ok(None) => {
            panic!("{command_text} ran past its time limit of {run_limit:?}, and was stopped")
        }
        Err(wait_error) => panic!("{command_text}: can't wait for it: {wait_error}"),
    }
}

/// How much of a program's output is kept: a script that prints without
/// end prints hundreds of megabytes before its time limit, and keeping
/// them on every thread of a test slows the reading down so much that the
/// program seems to hang.
const KEPT_OUTPUT_SIZE: u64 = 64 << 20;

/// Reads all of a pipe on a thread; nothing for no pipe.
fn read_pipe_whole(
    pipe_reader: Option<impl Read + Send + 'static>,
) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut pipe_bytes = Vec::new();
        if let Some(mut pipe_reader) = pipe_reader {
            let _ = (&mut pipe_reader)
                .take(KEPT_OUTPUT_SIZE)
                .read_to_end(&mut pipe_bytes);
            // The rest is read and dropped, so the program never waits.
            let _ = std::io::copy(&mut pipe_reader, &mut std::io::sink());
        }
        pipe_bytes
    })
}

/// The first `byte_count` bytes `child_process` prints, read within
/// `run_limit` (then its output is closed: the rest goes nowhere): past
/// it, it is stopped and the test fails, naming `command_text`.
pub fn read_first_within(
    child_process: &mut Child,
    byte_count: usize,
    run_limit: Duration,
    command_text: &str,
) -> Vec<u8> {
    let mut output_pipe = child_process.stdout.take().expect("its output is piped");
    let (bytes_sender, bytes_receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut first_bytes = vec![0; byte_count];
        let read_result = output_pipe
            .read_exact(&mut first_bytes)
            .map(|()| first_bytes);
        let _ = bytes_sender.send(read_result);
    });
    match bytes_receiver.recv_timeout(run_limit) {
        Ok(Ok(first_bytes)) => first_bytes,
        Ok(Err(read_error)) => panic!("{command_text}: can't read its output: {read_error}"),
        Err(_) => {
            let _ = child_process.kill();
            let _ = child_process.wait();
            panic!(
                "{command_text} printed nothing within its time limit of {run_limit:?}, and was stopped"
            );
        }
    }
}
