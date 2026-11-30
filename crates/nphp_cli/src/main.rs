//! The `nphp` command-line tool.

use std::process::ExitCode;

use nphp_syntax::{LineIndex, PhpVersion, lex_with};

const USAGE: &str = "\
nphp - a PHP 8.4+ engine written in Rust (early development)

Usage:
  nphp lex [--all] [--php 8.4|8.5] <file.php>
                                Print the tokens of a file
                                --all  also print whitespace and comments
                                --php  PHP version to lex as (default 8.5)
  nphp --version
  nphp --help";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("lex") => cmd_lex(&args[1..]),
        Some("--version" | "-V") => {
            println!("nphp {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--help" | "-h") => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn cmd_lex(args: &[String]) -> ExitCode {
    let mut show_trivia = false;
    let mut version = PhpVersion::LATEST;
    let mut path = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--all" => show_trivia = true,
            "--php" => match args.next().and_then(|v| PhpVersion::parse(v)) {
                Some(v) => version = v,
                None => {
                    eprintln!("error: --php must be 8.4 or 8.5 (older versions are not supported)");
                    return ExitCode::from(2);
                }
            },
            _ if path.is_none() && !arg.starts_with("--") => path = Some(arg),
            _ => {
                eprintln!("error: unexpected argument {arg:?}\n\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Some(path) = path else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let src = match std::fs::read(path) {
        Ok(src) => src,
        Err(e) => {
            eprintln!("error: cannot read {path}: {e}");
            return ExitCode::FAILURE;
        }
    };

    let result = lex_with(&src, version);
    let lines = LineIndex::new(&src);
    for token in &result.tokens {
        if token.kind.is_trivia() && !show_trivia {
            continue;
        }
        let (line, col) = lines.line_col(token.span.start);
        let text = String::from_utf8_lossy(token.text(&src));
        println!("{:>5}:{:<4} {:<22} {:?}", line, col, format!("{:?}", token.kind), text);
    }

    for err in &result.errors {
        let (line, col) = lines.line_col(err.span.start);
        eprintln!("{path}:{line}:{col}: error: {}", err.message);
    }
    if result.errors.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
