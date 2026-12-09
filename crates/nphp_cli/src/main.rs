//! The `nphp` command-line tool.

use std::io::Write;
use std::process::ExitCode;

mod cgi_main;
mod cli_server;
mod compile_command;
mod extension_list;
mod fpm_server;
mod ini_loading;
mod json_document;
mod php_cli;
mod run_command;
mod setting_json;

use nphp_syntax::{LineIndex, PhpVersion, lex_source_with_version, parse_source_with_version};

use nphp_ext_api::nphp_runtime::allocation_counter::CountingAllocator;

/// Counts allocated bytes for `memory_get_usage()`, as PHP's memory
/// manager does.
#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

const USAGE_TEXT: &str = "\
nphp - a PHP 8.5+ engine written in Rust (early development)

nphp takes the options of the php command (listed above), and these
commands of its own:

  nphp lex [--all] [--php 8.5] <file.php>
                                Print the tokens of a file
                                --all  also print whitespace and comments
                                --php  PHP version to lex as (default 8.5)
  nphp parse [--php 8.5] <file.php>
                                Print the syntax tree of a file and any
                                syntax errors
  nphp run [-n] [-c path] [-d name=value]... [--settings file.json]
           [--php 8.5] <file.php> [args...]
                                Run a PHP file. The compiler doesn't cover
                                the whole language yet: code it can't
                                compile exits with code 3 (not supported
                                yet)
                                --bundle <bundle> (repeatable) runs from a
                                site's bundles, in order, mounted at
                                --mount <folder> (default: the current one)
                                --settings: PHP settings as JSON (also for
                                nphp serve and nphp fpm); -d wins
  nphp compile <folder> -o <bundle> [--base <bundle>] [--data <pattern>]...
                                Compile every PHP file of a folder into one
                                bundle file (nphp compile --help for more)
  nphp check [--php 8.5] <file-or-dir>...
                                Parse files (folders are searched for .php
                                files) and report only syntax errors
  nphp request -S <addr>:<port> [-t docroot] [-d name=value]... [router.php]
                                Read one HTTP request from standard input,
                                answer it as `nphp -S` would (the same
                                $_SERVER, $_GET, $_POST, $_COOKIE and
                                $_FILES), and write the raw HTTP response to
                                standard output
  nphp fpm [--listen 127.0.0.1:9000|/path.sock] [-y fpm.conf] [--workers 5]
           [--max-requests 0] [-c path] [-n] [-d name=value]...
                                Serve PHP over FastCGI for nginx or Caddy, as
                                php-fpm does (nphp fpm --help for more)
  nphp serve [--listen 127.0.0.1:8080] [--root dir] [--router file.php]
             [--workers N] [--max-requests 0] [-c path] [-n] [-d name=value]...
                                Serve a site over HTTP/1.1: static files and
                                PHP scripts on a pool of workers (nphp serve
                                --help for more)
  nphp cgi [php-cgi's options]  Run as php-cgi (also as a link named nphp-cgi
                                or php-cgi): a CGI program, a FastCGI server
                                (-b <address>, or a socket on standard input)
                                or a script from a shell (nphp cgi -h)
  nphp -V                       Print nphp's own version";

/// Reports an unsupported `--php` value.
fn report_bad_version() {
    let supported_version_items: Vec<_> = PhpVersion::SUPPORTED_VERSION_ITEMS
        .iter()
        .map(|php_version| php_version.get_version_text())
        .collect();
    eprintln!(
        "error: --php must be {} (PHP 8.4 and older are not supported)",
        supported_version_items.join(" or ")
    );
}

/// Prints a line to standard output. If the reader has gone away (as in
/// `nphp parse big.php | head`), exits quietly instead of panicking.
macro_rules! write_output_line {
    ($($format_arg:tt)*) => {
        if let Err(write_error) = writeln!(std::io::stdout().lock(), $($format_arg)*) {
            if write_error.kind() == std::io::ErrorKind::BrokenPipe {
                std::process::exit(0);
            }
            eprintln!("error: cannot write output: {write_error}");
            std::process::exit(1);
        }
    };
}

fn main() -> ExitCode {
    use std::os::unix::ffi::OsStringExt;
    let mut raw_arg_items: Vec<Vec<u8>> = std::env::args_os().map(OsStringExt::into_vec).collect();
    let program_name = if raw_arg_items.is_empty() {
        b"php".to_vec()
    } else {
        raw_arg_items.remove(0)
    };
    let arg_items: Vec<String> = raw_arg_items
        .iter()
        .map(|arg_bytes| String::from_utf8_lossy(arg_bytes).into_owned())
        .collect();
    if cgi_main::is_cgi_program_name(&program_name) {
        return cgi_main::run_cgi_command(&program_name, &raw_arg_items);
    }
    match arg_items.first().map(String::as_str) {
        Some("cgi") => cgi_main::run_cgi_command(b"nphp-cgi", &raw_arg_items[1..]),
        Some("lex") => run_lex_command(&arg_items[1..]),
        Some("parse") => run_parse_command(&arg_items[1..]),
        Some("check") => run_check_command(&arg_items[1..]),
        Some("run") => run_command::execute_run_command(&arg_items[1..]),
        Some("compile") => compile_command::run_compile_command(&arg_items[1..]),
        Some("fpm") => fpm_server::run_fpm_command(&arg_items[1..]),
        Some("serve") => cli_server::run_serve_command(&arg_items[1..]),
        Some("request") => php_cli::run_php_command_for(
            &program_name,
            &raw_arg_items[1..],
            php_cli::ServerMode::SingleRequest,
        ),
        Some("-V") => {
            write_output_line!("nphp {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("-h" | "--help") => {
            php_cli::print_usage(&program_name);
            write_output_line!("{USAGE_TEXT}");
            ExitCode::SUCCESS
        }
        // Anything else is PHP's command line.
        _ => php_cli::run_php_command(&program_name, &raw_arg_items),
    }
}

/// Options shared by `lex` and `parse`.
struct FileCommandOption {
    input_path: String,
    php_version: PhpVersion,
    show_trivia: bool,
}

fn parse_file_command_option(
    arg_items: &[String],
    allow_all: bool,
) -> Result<FileCommandOption, ExitCode> {
    let mut show_trivia = false;
    let mut php_version = PhpVersion::LATEST_VERSION;
    let mut input_path = None;
    let mut arg_iter = arg_items.iter();
    while let Some(arg_text) = arg_iter.next() {
        match arg_text.as_str() {
            "--all" if allow_all => show_trivia = true,
            "--php" => match arg_iter
                .next()
                .and_then(|version_text| PhpVersion::parse_version_text(version_text))
            {
                Some(parsed_version) => php_version = parsed_version,
                None => {
                    report_bad_version();
                    return Err(ExitCode::from(2));
                }
            },
            _ if input_path.is_none() && !arg_text.starts_with("--") => {
                input_path = Some(arg_text.clone())
            }
            _ => {
                eprintln!("error: unexpected argument {arg_text:?}\n\n{USAGE_TEXT}");
                return Err(ExitCode::from(2));
            }
        }
    }
    match input_path {
        Some(input_path) => Ok(FileCommandOption {
            input_path,
            php_version,
            show_trivia,
        }),
        None => {
            eprintln!("{USAGE_TEXT}");
            Err(ExitCode::from(2))
        }
    }
}

fn read_input_file(input_path: &str) -> Result<Vec<u8>, ExitCode> {
    std::fs::read(input_path).map_err(|read_error| {
        eprintln!("error: cannot read {input_path}: {read_error}");
        ExitCode::FAILURE
    })
}

fn run_parse_command(arg_items: &[String]) -> ExitCode {
    let FileCommandOption {
        input_path,
        php_version,
        ..
    } = match parse_file_command_option(arg_items, false) {
        Ok(command_option) => command_option,
        Err(exit_code) => return exit_code,
    };
    let source_code = match read_input_file(&input_path) {
        Ok(source_code) => source_code,
        Err(exit_code) => return exit_code,
    };
    let parse_result = parse_source_with_version(&source_code, php_version);
    write_output_line!("{:#?}", parse_result.source_file);
    let line_index = LineIndex::new(&source_code);
    for error_item in &parse_result.error_items {
        let (line_number, column_number) =
            line_index.find_line_column(error_item.source_span.start_offset);
        eprintln!(
            "{input_path}:{line_number}:{column_number}: error: {}",
            error_item.error_message
        );
    }
    if parse_result.error_items.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn run_check_command(arg_items: &[String]) -> ExitCode {
    let mut php_version = PhpVersion::LATEST_VERSION;
    let mut root_path_items = Vec::new();
    let mut arg_iter = arg_items.iter();
    while let Some(arg_text) = arg_iter.next() {
        match arg_text.as_str() {
            "--php" => match arg_iter
                .next()
                .and_then(|version_text| PhpVersion::parse_version_text(version_text))
            {
                Some(parsed_version) => php_version = parsed_version,
                None => {
                    report_bad_version();
                    return ExitCode::from(2);
                }
            },
            _ if !arg_text.starts_with("--") => {
                root_path_items.push(std::path::PathBuf::from(arg_text))
            }
            _ => {
                eprintln!("error: unexpected argument {arg_text:?}\n\n{USAGE_TEXT}");
                return ExitCode::from(2);
            }
        }
    }
    if root_path_items.is_empty() {
        eprintln!("{USAGE_TEXT}");
        return ExitCode::from(2);
    }

    let mut file_path_items = Vec::new();
    for root_path in &root_path_items {
        if let Err(read_error) = collect_php_file_items(root_path, &mut file_path_items) {
            eprintln!("error: cannot read {}: {read_error}", root_path.display());
            return ExitCode::FAILURE;
        }
    }
    file_path_items.sort();

    let started_at = std::time::Instant::now();
    let mut byte_count = 0usize;
    let mut failed_count = 0usize;
    let mut parse_duration = std::time::Duration::ZERO;
    for file_path in &file_path_items {
        let source_code = match std::fs::read(file_path) {
            Ok(source_code) => source_code,
            Err(read_error) => {
                eprintln!("{}: error: cannot read: {read_error}", file_path.display());
                failed_count += 1;
                continue;
            }
        };
        byte_count += source_code.len();
        let parse_started_at = std::time::Instant::now();
        let parse_result = parse_source_with_version(&source_code, php_version);
        parse_duration += parse_started_at.elapsed();
        if !parse_result.error_items.is_empty() {
            failed_count += 1;
            let line_index = LineIndex::new(&source_code);
            for error_item in &parse_result.error_items {
                let (line_number, column_number) =
                    line_index.find_line_column(error_item.source_span.start_offset);
                write_output_line!(
                    "{}:{line_number}:{column_number}: error: {}",
                    file_path.display(),
                    error_item.error_message
                );
            }
        }
    }
    let megabyte_count = byte_count as f64 / 1_000_000.0;
    eprintln!(
        "checked {} files ({megabyte_count:.1} MB) as PHP {php_version} in {:.2}s (parsing: {:.2}s, {:.0} MB/s); {failed_count} with errors",
        file_path_items.len(),
        started_at.elapsed().as_secs_f64(),
        parse_duration.as_secs_f64(),
        megabyte_count / parse_duration.as_secs_f64().max(1e-9),
    );
    if failed_count == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Adds `input_path` if it is a file, or every `.php` file below it if it
/// is a folder. Symbolic links to folders are not followed.
fn collect_php_file_items(
    input_path: &std::path::Path,
    file_path_items: &mut Vec<std::path::PathBuf>,
) -> std::io::Result<()> {
    let path_metadata = std::fs::symlink_metadata(input_path)?;
    if path_metadata.is_dir() {
        for dir_entry in std::fs::read_dir(input_path)? {
            let dir_entry = dir_entry?;
            let entry_path = dir_entry.path();
            let file_type = dir_entry.file_type()?;
            if file_type.is_dir() {
                collect_php_file_items(&entry_path, file_path_items)?;
            } else if file_type.is_file()
                && entry_path
                    .extension()
                    .is_some_and(|file_extension| file_extension == "php")
            {
                file_path_items.push(entry_path);
            }
        }
    } else {
        file_path_items.push(input_path.to_path_buf());
    }
    Ok(())
}

fn run_lex_command(arg_items: &[String]) -> ExitCode {
    let FileCommandOption {
        input_path,
        php_version,
        show_trivia,
    } = match parse_file_command_option(arg_items, true) {
        Ok(command_option) => command_option,
        Err(exit_code) => return exit_code,
    };
    let source_code = match read_input_file(&input_path) {
        Ok(source_code) => source_code,
        Err(exit_code) => return exit_code,
    };

    let lex_result = lex_source_with_version(&source_code, php_version);
    let line_index = LineIndex::new(&source_code);
    for token_item in &lex_result.token_items {
        if token_item.token_kind.is_trivia() && !show_trivia {
            continue;
        }
        let (line_number, column_number) =
            line_index.find_line_column(token_item.source_span.start_offset);
        let token_text = String::from_utf8_lossy(token_item.get_source_text(&source_code));
        write_output_line!(
            "{:>5}:{:<4} {:<22} {:?}",
            line_number,
            column_number,
            format!("{:?}", token_item.token_kind),
            token_text
        );
    }

    for error_item in &lex_result.error_items {
        let (line_number, column_number) =
            line_index.find_line_column(error_item.source_span.start_offset);
        eprintln!(
            "{input_path}:{line_number}:{column_number}: error: {}",
            error_item.error_message
        );
    }
    if lex_result.error_items.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
