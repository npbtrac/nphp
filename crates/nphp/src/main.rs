//! `nphp`: a new, simple PHP engine (epic 12, #79). It runs two scripts,
//! `loop_sum.php` and an `index.php` that includes `view.php`, and
//! refuses everything else, in two modes:
//!
//! - interpreter mode, `nphp <file.php>`, reads a script and runs it;
//! - compiler mode, `nphp compile <file.php> -o <program>`, writes a
//!   machine code program that runs with no nphp and no PHP installed.
//!
//! Neither mode is built yet: they come in stories 3 and 5. See
//! `dev-docs/00-overview.md`.

use std::process::ExitCode;

const USAGE_TEXT: &str = "\
nphp - a new, simple PHP engine (epic 12: two scripts, two modes)

Usage:
  nphp <file.php>                         Run a script (interpreter mode;
                                          not built yet)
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
        Some(_) => report_not_built("interpreter mode", "3"),
    }
}

/// A mode that a later story of epic 12 builds.
fn report_not_built(mode_name: &str, story_number: &str) -> ExitCode {
    eprintln!("nphp: {mode_name} is not built yet (epic 12, story {story_number})");
    ExitCode::FAILURE
}
