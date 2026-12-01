//! `nphp run <file.php>`: executes a PHP file.
//!
//! This is a stand-in until the bytecode compiler and VM exist (roadmap
//! step 2). It supports almost nothing: text outside `<?php ... ?>`, and
//! `echo` of string and integer literals. Anything else stops with
//! [`UNSUPPORTED_EXIT_CODE`], so the test runners can tell "not supported
//! yet" apart from "wrong output". Each later step makes it run more.
//!
//! What it does support behaves exactly like `php`: the same output bytes,
//! the same exit code, and parse errors reported the way PHP's CLI reports
//! them.

use std::io::Write;
use std::process::ExitCode;

use nphp_syntax::syntax_tree::{ExprKind, ExprNode, StmtKind, StmtNode};
use nphp_syntax::{LineIndex, PhpVersion, SourceSpan, parse_source_with_version};

/// The exit code for a program that uses something nphp can't run yet.
/// PHP itself exits with 0 or 255, never 3.
pub const UNSUPPORTED_EXIT_CODE: u8 = 3;

/// PHP's exit code after a fatal or parse error.
const FATAL_EXIT_CODE: u8 = 255;

pub fn execute_run_command(arg_item_slice: &[String]) -> ExitCode {
    let run_option = match parse_run_option(arg_item_slice) {
        Ok(run_option) => run_option,
        Err(exit_code) => return exit_code,
    };
    let source_code = match std::fs::read(&run_option.input_path) {
        Ok(source_code) => source_code,
        Err(_) => {
            // PHP's own message for a missing script.
            eprintln!("Could not open input file: {}", run_option.input_path);
            return ExitCode::from(1);
        }
    };
    // PHP reports the main script by its full path.
    let script_path = std::fs::canonicalize(&run_option.input_path)
        .map(|full_path| full_path.display().to_string())
        .unwrap_or_else(|_| run_option.input_path.clone());

    let parse_result = parse_source_with_version(&source_code, run_option.php_version);
    let line_index = LineIndex::new(&source_code);
    if let Some(first_error) = parse_result.error_items.first() {
        let line_number = find_line_number(&line_index, first_error.source_span);
        // PHP prints parse errors to standard output when display_errors
        // is on, which is what the test runners use.
        let mut standard_output = std::io::stdout().lock();
        let _ = write!(
            standard_output,
            "\nParse error: {} in {script_path} on line {line_number}\n",
            first_error.error_message
        )
        .and_then(|()| standard_output.flush());
        return ExitCode::from(FATAL_EXIT_CODE);
    }

    let mut program_runner = ProgramRunner {
        output_buffer: Vec::new(),
        line_index: &line_index,
    };
    let run_outcome = program_runner.run_stmt_items(&parse_result.source_file.stmt_items);
    let mut standard_output = std::io::stdout().lock();
    if standard_output
        .write_all(&program_runner.output_buffer)
        .and_then(|()| standard_output.flush())
        .is_err()
    {
        return ExitCode::FAILURE;
    }
    match run_outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(unsupported_feature) => {
            eprintln!(
                "nphp: not supported yet: {} in {script_path} on line {}",
                unsupported_feature.feature_name, unsupported_feature.line_number
            );
            ExitCode::from(UNSUPPORTED_EXIT_CODE)
        }
    }
}

/// Options for `nphp run`.
struct RunOption {
    input_path: String,
    php_version: PhpVersion,
}

/// Reads `[-d key=value]... [--php 8.5] <file.php> [script arguments]`. `-d` settings are
/// accepted, as the test runners pass them to both `php` and nphp, but
/// none of them is used yet.
fn parse_run_option(arg_item_slice: &[String]) -> Result<RunOption, ExitCode> {
    let mut php_version = PhpVersion::LATEST_VERSION;
    let mut input_path = None;
    let mut arg_iter = arg_item_slice.iter();
    while let Some(arg_text) = arg_iter.next() {
        match arg_text.as_str() {
            "-n" => {}
            "-d" => {
                if arg_iter.next().is_none() {
                    eprintln!("error: -d needs a setting, as in -d display_errors=1");
                    return Err(ExitCode::from(2));
                }
            }
            "--php" => match arg_iter
                .next()
                .and_then(|version_text| PhpVersion::parse_version_text(version_text))
            {
                Some(parsed_version) => php_version = parsed_version,
                None => {
                    crate::report_bad_version();
                    return Err(ExitCode::from(2));
                }
            },
            _ if arg_text.starts_with("-d") && arg_text.len() > 2 => {}
            _ if !arg_text.starts_with('-') => {
                // Like php, everything after the script belongs to the
                // script (its $argv), which nphp doesn't pass on yet.
                input_path = Some(arg_text.clone());
                break;
            }
            _ => {
                eprintln!(
                    "error: unexpected argument {arg_text:?}\n\n{}",
                    crate::USAGE_TEXT
                );
                return Err(ExitCode::from(2));
            }
        }
    }
    match input_path {
        Some(input_path) => Ok(RunOption {
            input_path,
            php_version,
        }),
        None => {
            eprintln!("{}", crate::USAGE_TEXT);
            Err(ExitCode::from(2))
        }
    }
}

/// Something in the program that nphp can't run yet.
struct UnsupportedFeature {
    feature_name: String,
    line_number: u32,
}

/// Runs a parsed program, collecting its output.
struct ProgramRunner<'run> {
    output_buffer: Vec<u8>,
    line_index: &'run LineIndex,
}

impl ProgramRunner<'_> {
    fn run_stmt_items(&mut self, stmt_item_slice: &[StmtNode]) -> Result<(), UnsupportedFeature> {
        for stmt_item in stmt_item_slice {
            match &stmt_item.stmt_kind {
                StmtKind::InlineHtml(html_text) => {
                    self.output_buffer
                        .extend_from_slice(html_text.get_byte_slice());
                }
                StmtKind::Echo(echo_expr_items) => {
                    for echo_expr in echo_expr_items {
                        self.echo_expr_value(echo_expr)?;
                    }
                }
                StmtKind::Nop => {}
                // Everything after `__halt_compiler();` is data, not code.
                StmtKind::HaltCompiler { .. } => return Ok(()),
                other_kind => {
                    return Err(self.make_unsupported_feature(
                        describe_stmt_kind(other_kind),
                        stmt_item.source_span,
                    ));
                }
            }
        }
        Ok(())
    }

    fn echo_expr_value(&mut self, echo_expr: &ExprNode) -> Result<(), UnsupportedFeature> {
        match &echo_expr.expr_kind {
            ExprKind::String(string_value) => {
                self.output_buffer
                    .extend_from_slice(string_value.get_byte_slice());
            }
            ExprKind::Int(int_value) => {
                self.output_buffer
                    .extend_from_slice(int_value.to_string().as_bytes());
            }
            _ => {
                return Err(self.make_unsupported_feature(
                    "this expression".to_string(),
                    echo_expr.source_span,
                ));
            }
        }
        Ok(())
    }

    fn make_unsupported_feature(
        &self,
        feature_name: String,
        source_span: SourceSpan,
    ) -> UnsupportedFeature {
        UnsupportedFeature {
            feature_name,
            line_number: find_line_number(self.line_index, source_span),
        }
    }
}

/// Names a statement kind for the "not supported yet" message, for
/// example `If` becomes "the `if` statement".
fn describe_stmt_kind(stmt_kind: &StmtKind) -> String {
    let debug_text = format!("{stmt_kind:?}");
    let kind_name: String = debug_text
        .chars()
        .take_while(|name_char| name_char.is_ascii_alphanumeric())
        .collect();
    format!("the {kind_name} statement")
}

fn find_line_number(line_index: &LineIndex, source_span: SourceSpan) -> u32 {
    line_index.find_line_column(source_span.start_offset).0
}
