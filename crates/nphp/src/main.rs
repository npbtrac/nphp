//! `nphp`: a new, simple PHP engine (epic 12, #79). It runs two scripts,
//! `loop_sum.php` and an `index.php` that includes `view.php`, and
//! refuses everything else, in two modes:
//!
//! - interpreter mode, `nphp <file.php>`, reads a script and runs it;
//! - compiler mode, `nphp compile <file.php> -o <program>`, writes a
//!   machine code program that runs with no nphp and no PHP installed.
//!
//! Interpreter mode is built (story 3); compiler mode comes in story 5.
//! See `dev-docs/00-overview.md`.

mod random_source;
mod script_bytecode;
mod script_error;
mod script_interpreter;
mod script_program;
mod script_reader;
mod source_lexer;

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use random_source::RandomSource;
use script_interpreter::{RunStop, run_script_program};
use script_reader::read_script_program;

/// The exit code of a script that is refused or stops with an error, as
/// PHP's for a fatal error.
const FAILURE_EXIT_CODE: u8 = 255;

/// The stack the script runs on: enough for the deepest nesting the
/// reader lets through.
const RUN_STACK_SIZE: usize = 256 * 1024 * 1024;

const USAGE_TEXT: &str = "\
nphp - a new, simple PHP engine (epic 12: two scripts, two modes)

Usage:
  nphp <file.php>                         Run a script (interpreter mode)
  nphp compile <file.php> -o <program>    Compile a script into a program
                                          (compiler mode; not built yet)
  nphp -h, --help                         Print this help
  nphp -V, --version                      Print nphp's version

nphp understands only what its two scripts use; dev-docs/00-overview.md
has the list.";

fn main() -> ExitCode {
    let argument_items: Vec<String> = std::env::args().skip(1).collect();
    match argument_items.first().map(String::as_str) {
        None => {
            eprintln!("{USAGE_TEXT}");
            ExitCode::from(2)
        }
        Some("-h" | "--help") => {
            println!("{USAGE_TEXT}");
            ExitCode::SUCCESS
        }
        Some("-V" | "--version") => {
            println!("nphp {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("compile") => report_not_built("compiler mode", "5"),
        Some(first_argument) if first_argument.starts_with('-') => {
            eprintln!("nphp: unknown option {first_argument:?}\n\n{USAGE_TEXT}");
            ExitCode::from(2)
        }
        Some(script_path) if argument_items.len() == 1 => run_interpreter(script_path),
        Some(_) => {
            eprintln!("nphp: interpreter mode takes one file\n\n{USAGE_TEXT}");
            ExitCode::from(2)
        }
    }
}

/// Interpreter mode: reads the script, then runs it on a thread with a
/// stack of [`RUN_STACK_SIZE`].
fn run_interpreter(script_path: &str) -> ExitCode {
    let script_path = script_path.to_string();
    let run_thread = std::thread::Builder::new()
        .stack_size(RUN_STACK_SIZE)
        .spawn(move || run_script_file(&script_path));
    match run_thread.map(|join_handle| join_handle.join()) {
        Ok(Ok(exit_code)) => exit_code,
        _ => {
            eprintln!("nphp: internal error: the script's thread failed");
            ExitCode::from(FAILURE_EXIT_CODE)
        }
    }
}

fn run_script_file(script_path: &str) -> ExitCode {
    let script_program = match read_script_program(Path::new(script_path), script_path) {
        Ok(script_program) => script_program,
        Err(script_error) => {
            eprintln!("{script_error}");
            return ExitCode::from(FAILURE_EXIT_CODE);
        }
    };
    let standard_output = std::io::stdout();
    let mut output_sink = std::io::BufWriter::with_capacity(64 * 1024, standard_output.lock());
    let mut random_source = RandomSource::create_seeded();
    let run_result = run_script_program(&script_program, &mut random_source, &mut output_sink);
    let flush_result = output_sink.flush();
    match (run_result, flush_result) {
        (Ok(()), Ok(())) => ExitCode::SUCCESS,
        (Err(RunStop::ScriptFailure(script_error)), _) => {
            eprintln!("{script_error}");
            ExitCode::from(FAILURE_EXIT_CODE)
        }
        // A reader that went away (`nphp x.php | head`) is not an error.
        (Err(RunStop::OutputFailure(io_error)), _) | (Ok(()), Err(io_error)) => {
            if io_error.kind() == std::io::ErrorKind::BrokenPipe {
                ExitCode::SUCCESS
            } else {
                eprintln!("nphp: cannot write the output: {io_error}");
                ExitCode::from(FAILURE_EXIT_CODE)
            }
        }
    }
}

/// A mode that a later story of epic 12 builds.
fn report_not_built(mode_name: &str, story_number: &str) -> ExitCode {
    eprintln!("nphp: {mode_name} is not built yet (epic 12, story {story_number})");
    ExitCode::FAILURE
}
