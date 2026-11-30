//! The `nphp` command-line tool.

use std::process::ExitCode;

use nphp_syntax::{LineIndex, lex};

const USAGE: &str = "\
nphp - an ahead-of-time PHP compiler (early development)

Usage:
  nphp lex [--all] <file.php>   Print the tokens of a file
                                (--all also prints whitespace and comments)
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
    let show_trivia = args.iter().any(|a| a == "--all");
    let Some(path) = args.iter().find(|a| !a.starts_with("--")) else {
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

    let result = lex(&src);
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
