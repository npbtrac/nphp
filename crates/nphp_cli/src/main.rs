//! The `nphp` command-line tool.

use std::io::Write;
use std::process::ExitCode;

use nphp_syntax::{LineIndex, PhpVersion, lex_with, parse_with};

const USAGE: &str = "\
nphp - a PHP 8.5+ engine written in Rust (early development)

Usage:
  nphp lex [--all] [--php 8.5] <file.php>
                                Print the tokens of a file
                                --all  also print whitespace and comments
                                --php  PHP version to lex as (default 8.5)
  nphp parse [--php 8.5] <file.php>
                                Print the syntax tree of a file and any
                                syntax errors
  nphp check [--php 8.5] <file-or-dir>...
                                Parse files (folders are searched for .php
                                files) and report only syntax errors
  nphp --version
  nphp --help";

/// Reports an unsupported `--php` value.
fn bad_version() {
    let supported: Vec<_> = PhpVersion::ALL.iter().map(|v| v.as_str()).collect();
    eprintln!(
        "error: --php must be {} (PHP 8.4 and older are not supported)",
        supported.join(" or ")
    );
}

/// Prints a line to standard output. If the reader has gone away (as in
/// `nphp parse big.php | head`), exits quietly instead of panicking.
macro_rules! out {
    ($($arg:tt)*) => {
        if let Err(e) = writeln!(std::io::stdout().lock(), $($arg)*) {
            if e.kind() == std::io::ErrorKind::BrokenPipe {
                std::process::exit(0);
            }
            eprintln!("error: cannot write output: {e}");
            std::process::exit(1);
        }
    };
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("lex") => cmd_lex(&args[1..]),
        Some("parse") => cmd_parse(&args[1..]),
        Some("check") => cmd_check(&args[1..]),
        Some("--version" | "-V") => {
            out!("nphp {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--help" | "-h") => {
            out!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// Options shared by `lex` and `parse`.
struct FileArgs {
    path: String,
    version: PhpVersion,
    show_trivia: bool,
}

fn file_args(args: &[String], allow_all: bool) -> Result<FileArgs, ExitCode> {
    let mut show_trivia = false;
    let mut version = PhpVersion::LATEST;
    let mut path = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--all" if allow_all => show_trivia = true,
            "--php" => match args.next().and_then(|v| PhpVersion::parse(v)) {
                Some(v) => version = v,
                None => {
                    bad_version();
                    return Err(ExitCode::from(2));
                }
            },
            _ if path.is_none() && !arg.starts_with("--") => path = Some(arg.clone()),
            _ => {
                eprintln!("error: unexpected argument {arg:?}\n\n{USAGE}");
                return Err(ExitCode::from(2));
            }
        }
    }
    match path {
        Some(path) => Ok(FileArgs {
            path,
            version,
            show_trivia,
        }),
        None => {
            eprintln!("{USAGE}");
            Err(ExitCode::from(2))
        }
    }
}

fn read_file(path: &str) -> Result<Vec<u8>, ExitCode> {
    std::fs::read(path).map_err(|e| {
        eprintln!("error: cannot read {path}: {e}");
        ExitCode::FAILURE
    })
}

fn cmd_parse(args: &[String]) -> ExitCode {
    let FileArgs { path, version, .. } = match file_args(args, false) {
        Ok(a) => a,
        Err(code) => return code,
    };
    let src = match read_file(&path) {
        Ok(src) => src,
        Err(code) => return code,
    };
    let result = parse_with(&src, version);
    out!("{:#?}", result.file);
    let lines = LineIndex::new(&src);
    for err in &result.errors {
        let (line, col) = lines.line_col(err.span.start);
        eprintln!("{path}:{line}:{col}: error: {}", err.message);
    }
    if result.errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn cmd_check(args: &[String]) -> ExitCode {
    let mut version = PhpVersion::LATEST;
    let mut roots = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--php" => match args.next().and_then(|v| PhpVersion::parse(v)) {
                Some(v) => version = v,
                None => {
                    bad_version();
                    return ExitCode::from(2);
                }
            },
            _ if !arg.starts_with("--") => roots.push(std::path::PathBuf::from(arg)),
            _ => {
                eprintln!("error: unexpected argument {arg:?}\n\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    if roots.is_empty() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }

    let mut files = Vec::new();
    for root in &roots {
        if let Err(e) = collect_php_files(root, &mut files) {
            eprintln!("error: cannot read {}: {e}", root.display());
            return ExitCode::FAILURE;
        }
    }
    files.sort();

    let started = std::time::Instant::now();
    let mut bytes = 0usize;
    let mut failed = 0usize;
    let mut parse_time = std::time::Duration::ZERO;
    for path in &files {
        let src = match std::fs::read(path) {
            Ok(src) => src,
            Err(e) => {
                eprintln!("{}: error: cannot read: {e}", path.display());
                failed += 1;
                continue;
            }
        };
        bytes += src.len();
        let t = std::time::Instant::now();
        let result = parse_with(&src, version);
        parse_time += t.elapsed();
        if !result.errors.is_empty() {
            failed += 1;
            let lines = LineIndex::new(&src);
            for err in &result.errors {
                let (line, col) = lines.line_col(err.span.start);
                out!("{}:{line}:{col}: error: {}", path.display(), err.message);
            }
        }
    }
    let mb = bytes as f64 / 1_000_000.0;
    eprintln!(
        "checked {} files ({mb:.1} MB) as PHP {version} in {:.2}s (parsing: {:.2}s, {:.0} MB/s); {failed} with errors",
        files.len(),
        started.elapsed().as_secs_f64(),
        parse_time.as_secs_f64(),
        mb / parse_time.as_secs_f64().max(1e-9),
    );
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Adds `path` if it is a file, or every `.php` file below it if it is a
/// folder. Symbolic links to folders are not followed.
fn collect_php_files(
    path: &std::path::Path,
    out: &mut Vec<std::path::PathBuf>,
) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() {
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let p = entry.path();
            let ft = entry.file_type()?;
            if ft.is_dir() {
                collect_php_files(&p, out)?;
            } else if ft.is_file() && p.extension().is_some_and(|e| e == "php") {
                out.push(p);
            }
        }
    } else {
        out.push(path.to_path_buf());
    }
    Ok(())
}

fn cmd_lex(args: &[String]) -> ExitCode {
    let FileArgs {
        path,
        version,
        show_trivia,
    } = match file_args(args, true) {
        Ok(a) => a,
        Err(code) => return code,
    };
    let src = match read_file(&path) {
        Ok(src) => src,
        Err(code) => return code,
    };

    let result = lex_with(&src, version);
    let lines = LineIndex::new(&src);
    for token in &result.tokens {
        if token.kind.is_trivia() && !show_trivia {
            continue;
        }
        let (line, col) = lines.line_col(token.span.start);
        let text = String::from_utf8_lossy(token.text(&src));
        out!(
            "{:>5}:{:<4} {:<22} {:?}",
            line,
            col,
            format!("{:?}", token.kind),
            text
        );
    }

    for err in &result.errors {
        let (line, col) = lines.line_col(err.span.start);
        eprintln!("{path}:{line}:{col}: error: {}", err.message);
    }
    if result.errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
