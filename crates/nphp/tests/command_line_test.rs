//! The `nphp` program's command line: its help, its version, and errors
//! for what it doesn't do (yet).

use std::process::{Command, Output};

fn run_nphp(argument_items: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nphp"))
        .args(argument_items)
        .output()
        .expect("nphp runs")
}

fn read_output_text(output_bytes: &[u8]) -> String {
    String::from_utf8_lossy(output_bytes).into_owned()
}

#[test]
fn check_help_and_version() {
    for help_option in ["-h", "--help"] {
        let help_output = run_nphp(&[help_option]);
        assert_eq!(help_output.status.code(), Some(0));
        let help_text = read_output_text(&help_output.stdout);
        assert!(
            help_text.starts_with("nphp - a new, simple PHP engine"),
            "{help_text}"
        );
        assert!(
            help_text.contains("nphp compile <file.php> -o <program>"),
            "{help_text}"
        );
    }
    for version_option in ["-V", "--version"] {
        let version_output = run_nphp(&[version_option]);
        assert_eq!(version_output.status.code(), Some(0));
        assert_eq!(
            read_output_text(&version_output.stdout),
            format!("nphp {}\n", env!("CARGO_PKG_VERSION"))
        );
    }
}

#[test]
fn check_usage_errors() {
    let bare_output = run_nphp(&[]);
    assert_eq!(bare_output.status.code(), Some(2));
    assert!(read_output_text(&bare_output.stderr).starts_with("nphp - a new, simple PHP engine"));
    let unknown_output = run_nphp(&["--fpm"]);
    assert_eq!(unknown_output.status.code(), Some(2));
    assert!(read_output_text(&unknown_output.stderr).starts_with("nphp: unknown option \"--fpm\""));
}

/// Compiler mode says which story builds it; the old engine's commands
/// are gone, so `nphp run` looks for a script named `run`.
#[test]
fn check_compiler_not_built_yet() {
    let compile_output = run_nphp(&["compile", "loop_sum.php", "-o", "loop_sum"]);
    assert_eq!(compile_output.status.code(), Some(1));
    assert_eq!(
        read_output_text(&compile_output.stderr),
        "nphp: compiler mode is not built yet (epic 12, story 5)\n"
    );
    for old_command in ["run", "fpm", "serve", "lex"] {
        let old_output = run_nphp(&[old_command]);
        assert_eq!(old_output.status.code(), Some(255), "{old_command}");
        assert_eq!(
            read_output_text(&old_output.stderr),
            format!("nphp: cannot read a file: no such file in {old_command}\n")
        );
    }
    let two_output = run_nphp(&["a.php", "b.php"]);
    assert_eq!(two_output.status.code(), Some(2));
    assert!(
        read_output_text(&two_output.stderr).starts_with("nphp: interpreter mode takes one file")
    );
}
