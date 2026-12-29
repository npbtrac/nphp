//! `nphp`: a new, simple PHP engine (epic 12, #79). It runs what
//! `dev-docs/00-overview.md` lists and refuses everything else, in two
//! modes:
//!
//! - interpreter mode, `nphp <file.php>`, reads a script and runs it;
//! - compiler mode, `nphp compile <file.php> -o <program>`, writes a
//!   machine code program that runs with no nphp and no PHP installed.
//!
//! See `dev-docs/00-overview.md`.

extern crate alloc;

// Shared with the runtime, which uses other parts of it.
#[allow(dead_code)]
mod array_blocks;
mod array_builders;
mod array_functions;
// As above.
mod array_items;
mod array_looks;
mod array_paths;
#[allow(dead_code)]
mod closure_blocks;
mod closure_sources;
mod direct_lexer;
mod extension_calls;
mod extension_needs;
mod extension_pieces;
mod extension_place;
mod joined_globals;
mod known_functions;
mod linked_variables;
mod looked_results;
mod plain_loops;
mod plain_names;
mod program_walk;
mod reference_blocks;
mod settled_paths;
mod shared_arguments;
mod shared_names;
mod shared_variables;
// Shared with the runtime, which uses other parts of it.
#[allow(dead_code)]
mod extension_registry;
mod float_functions;
mod loaded_extensions;
mod native_compiler;
// Shared with the runtime, which uses some of it alone.
mod eval_code_store;
mod included_code;
mod item_scans;
mod key_texts;
mod name_hasher;
mod name_lists;
#[allow(dead_code)]
mod native_layout;
mod number_functions;
mod own_arguments;
mod path_store;
mod php_messages;
mod php_name_catalogue;
mod php_settings;
mod quick_arrays;
mod quick_builds;
mod quick_changes;
mod quick_texts;
mod random_source;
mod request_protocol;
mod scope_names;
mod scope_rules;
mod script_bytecode;
mod script_clock;
mod script_error;
mod script_interpreter;
mod script_memory;
mod script_program;
mod script_reader;
mod script_server;
mod text_changes;
mod text_codes;
mod text_formats;
mod text_functions;
mod text_lists;
mod text_maker;
mod text_parts;
mod text_scans;
mod text_searches;
mod type_functions;
// Strings, floats and the other types come with the next stories.
mod script_allocator;
#[allow(dead_code)]
mod script_value;
mod seeded_source;
mod setting_files;
mod site_check;
mod site_lexer;
mod site_reader;
mod slot_paths;
mod small_blocks;
// A compiled program finds paths and the time with it too.
mod slot_types;
#[allow(dead_code)]
#[path = "../runtime/source_files.rs"]
mod source_files;
mod source_lexer;
mod source_words;
#[cfg(test)]
#[path = "../runtime/text_heap.rs"]
mod text_heap;
mod value_printers;
mod value_rules;
mod value_sorts;
mod value_types;
mod walk_records;
mod whole_loops;
mod x86_assembler;

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use random_source::RandomSource;
use script_interpreter::{RunStop, run_script_program};
use script_reader::{FileReading, read_script_program};
use setting_files::{SettingOptions, StartSettings, find_start_settings, keep_start_settings};

/// The exit code of a script that is refused or stops with an error, as
/// PHP's for a fatal error.
const FAILURE_EXIT_CODE: u8 = 255;

/// The stack the script runs on: enough for the deepest nesting the
/// reader lets through, and for error handlers nested to their limit
/// (about 3 KiB each). A debug build's frames are ten times larger, so
/// it reserves more (only what is touched takes memory).
const RUN_STACK_SIZE: usize = if cfg!(debug_assertions) {
    1024 * 1024 * 1024
} else {
    256 * 1024 * 1024
};

/// The most bytes of a program's file given to the system in one write.
///
/// Linux keeps what was just written in blocks as large as each write, up
/// to 2 MiB, and some versions map a whole such block into a program that
/// reads one page of it. On ext4 with Linux 6.18, `script-epic-15.php`'s
/// program, run right after it is compiled as a test or a deploy does,
/// holds 1,672 KiB when it was written in one piece, 1,404 in pieces of
/// 64 KiB and 1,280 a page at a time: then only the 64 KiB around each
/// page it reads. (With Linux 7.0 it holds the same however it is
/// written.)
const PROGRAM_WRITE_SIZE: usize = 4096;

const USAGE_TEXT: &str = "\
nphp - a new, simple PHP engine with two modes

Usage:
  nphp [settings] <file.php>              Run a script (interpreter mode)
  nphp compile [settings] <file.php> -o <program> [--root <folder>]
                                          Compile a script into a program
                                          for Linux on x86-64 (compiler mode);
                                          the site's root is the script's
                                          folder, or --root's; the program
                                          has the settings it was compiled
                                          with
  nphp serve <folder> --http [host:]port  Serve the folder's scripts over HTTP
  nphp serve <folder> --fastcgi [host:]port
                                          Serve them to Apache or nginx
                                          (FastCGI); the host is 127.0.0.1
                                          when left out
  nphp check <folder> [--leave-out <folder>]... [--format text|json]
                                          List what the folder's PHP files
                                          use that nphp doesn't have; runs
                                          none of them
  nphp -h, --help                         Print this help
  nphp -V, --version                      Print nphp's version

Settings, as php's:
  -d <name>=<value>                       Give a setting a value
  -c <file or folder>                     Read this ini file (else PHPRC's)
  -n                                      Read no ini file

nphp understands only a part of PHP; dev-docs/00-overview.md has the list.";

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
        Some("serve") => match argument_items.as_slice() {
            [_, folder_path, protocol_option, address_text] => {
                run_server(folder_path, protocol_option, address_text)
            }
            _ => report_serve_usage(),
        },
        Some("compile") => match read_compile_options(&argument_items[1..]) {
            Some(compile_options) => {
                run_on_large_stack(move || compile_script_file(&compile_options))
            }
            None => {
                eprintln!(
                    "nphp: compile takes a file, -o and the program's path, and may take --root and a folder\n\n{USAGE_TEXT}"
                );
                ExitCode::from(2)
            }
        },
        Some("check") => check_site(&argument_items[1..]),
        Some(_) => run_interpreter(&argument_items),
    }
}

/// `nphp check <folder>`. Never a part of `main`: a script would hold
/// its code in memory too.
#[cold]
#[inline(never)]
fn check_site(argument_items: &[String]) -> ExitCode {
    match site_check::read_check_options(argument_items) {
        Ok(check_options) => {
            run_on_large_stack(move || site_check::check_site_folder(&check_options))
        }
        Err(usage_message) => {
            eprintln!("nphp: {usage_message}\n\n{USAGE_TEXT}");
            ExitCode::from(2)
        }
    }
}

/// Interpreter mode: reads the settings, then the script, then runs it.
fn run_interpreter(argument_items: &[String]) -> ExitCode {
    let mut setting_options = SettingOptions::default();
    let mut script_path = None;
    let mut argument_iterator = argument_items.iter().cloned();
    while let Some(argument_text) = argument_iterator.next() {
        if argument_text.starts_with('-') && argument_text.len() > 1 && script_path.is_none() {
            match setting_options.take_option(&argument_text, &mut argument_iterator) {
                Ok(true) => continue,
                Ok(false) => {
                    eprintln!("nphp: unknown option {argument_text:?}\n\n{USAGE_TEXT}");
                    return ExitCode::from(2);
                }
                Err(option_message) => {
                    eprintln!("{option_message}\n\n{USAGE_TEXT}");
                    return ExitCode::from(2);
                }
            }
        }
        if script_path.replace(argument_text).is_some() {
            eprintln!("nphp: interpreter mode takes one file\n\n{USAGE_TEXT}");
            return ExitCode::from(2);
        }
    }
    let Some(script_path) = script_path else {
        eprintln!("nphp: interpreter mode takes a file\n\n{USAGE_TEXT}");
        return ExitCode::from(2);
    };
    if let Err(exit_code) = keep_settings(&setting_options) {
        return exit_code;
    }
    run_on_large_stack(move || run_script_file(&script_path))
}

/// Reads the settings the script starts with, and keeps them; `Err` with
/// the exit code when nphp can't read them.
fn keep_settings(setting_options: &SettingOptions) -> Result<(), ExitCode> {
    match StartSettings::read_settings(setting_options) {
        Ok(start_settings) => {
            keep_start_settings(start_settings);
            Ok(())
        }
        Err(settings_message) => {
            eprintln!("{settings_message}");
            Err(ExitCode::from(FAILURE_EXIT_CODE))
        }
    }
}

/// Runs `mode_function` on a thread with a stack of [`RUN_STACK_SIZE`].
fn run_on_large_stack(mode_function: impl FnOnce() -> ExitCode + Send + 'static) -> ExitCode {
    let run_thread = std::thread::Builder::new()
        .stack_size(RUN_STACK_SIZE)
        .spawn(|| {
            script_allocator::keep_thread_blocks();
            extension_place::note_script_stack(RUN_STACK_SIZE);
            mode_function()
        });
    match run_thread.map(|join_handle| join_handle.join()) {
        Ok(Ok(exit_code)) => exit_code,
        _ => {
            eprintln!("nphp: internal error: the script's thread failed");
            ExitCode::from(FAILURE_EXIT_CODE)
        }
    }
}

fn run_script_file(script_path: &str) -> ExitCode {
    let script_program = match read_script_program(
        Path::new(script_path),
        script_path,
        FileReading::CheckedAtIncludes,
    ) {
        Ok(script_program) => script_program,
        Err(script_error) => return report_reading_error(script_error),
    };
    let standard_output = std::io::stdout();
    let mut output_sink = std::io::BufWriter::with_capacity(64 * 1024, standard_output.lock());
    let mut random_source = RandomSource::create_seeded();
    let run_result = run_script_program(&script_program, &mut random_source, &mut output_sink);
    let flush_result = output_sink.flush();
    match (run_result, flush_result) {
        (Ok(()), Ok(())) => ExitCode::SUCCESS,
        // What it prints is printed already, and so is an error of PHP's.
        (Err(RunStop::ScriptExited(exit_status)), _) => {
            ExitCode::from(exit_status.unwrap_or_default())
        }
        (Err(RunStop::PhpFatal(_)), _) => ExitCode::from(FAILURE_EXIT_CODE),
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

/// `nphp serve <folder> --http|--fastcgi [host:]port`.
fn run_server(folder_path: &str, protocol_option: &str, address_text: &str) -> ExitCode {
    let serve_protocol = match protocol_option {
        "--http" => request_protocol::ServeProtocol::PlainHttp,
        "--fastcgi" => request_protocol::ServeProtocol::FastCgi,
        _ => return report_serve_usage(),
    };
    let Some(listen_address) = request_protocol::parse_listen_address(address_text) else {
        eprintln!("nphp: {address_text:?} is not [host:]port, with an IPv4 host");
        return ExitCode::from(2);
    };
    if !Path::new(folder_path).is_dir() {
        eprintln!("nphp: {folder_path} is not a folder");
        return ExitCode::from(2);
    }
    match script_server::serve_folder(Path::new(folder_path), listen_address, serve_protocol) {
        Ok(()) => ExitCode::SUCCESS,
        Err(io_error) => {
            eprintln!("nphp: cannot serve on {listen_address}: {io_error}");
            ExitCode::FAILURE
        }
    }
}

fn report_serve_usage() -> ExitCode {
    eprintln!("nphp: serve takes a folder, --http or --fastcgi, and [host:]port\n\n{USAGE_TEXT}");
    ExitCode::from(2)
}

/// What `nphp compile` was given.
struct CompileOptions {
    script_path: String,
    program_path: String,
    /// The folder `--root` gave, if any.
    root_folder: Option<String>,
    /// `-n`, `-c` and `-d`.
    setting_options: SettingOptions,
}

/// `compile`'s arguments, in any order: the script, `-o <program>`,
/// `--root <folder>` and the settings; `None` when they are not that.
fn read_compile_options(argument_items: &[String]) -> Option<CompileOptions> {
    let mut script_path = None;
    let mut program_path = None;
    let mut root_folder = None;
    let mut setting_options = SettingOptions::default();
    let mut argument_iterator = argument_items.iter().cloned();
    while let Some(argument_text) = argument_iterator.next() {
        let option_target = match argument_text.as_str() {
            "-o" => &mut program_path,
            "--root" => &mut root_folder,
            other_text if other_text.starts_with('-') => {
                if setting_options
                    .take_option(other_text, &mut argument_iterator)
                    .ok()?
                {
                    continue;
                }
                return None;
            }
            _ => {
                if script_path.replace(argument_text).is_some() {
                    return None;
                }
                continue;
            }
        };
        if option_target.replace(argument_iterator.next()?).is_some() {
            return None;
        }
    }
    Some(CompileOptions {
        script_path: script_path?,
        program_path: program_path?,
        root_folder,
        setting_options,
    })
}

/// The site's root when compiling: the folder `--root` gave, or the
/// script's, with every link followed.
fn find_compile_root(compile_options: &CompileOptions) -> Result<String, String> {
    let root_folder = match &compile_options.root_folder {
        Some(root_folder) => Path::new(root_folder).to_path_buf(),
        None => match Path::new(&compile_options.script_path).parent() {
            Some(script_folder) if !script_folder.as_os_str().is_empty() => {
                script_folder.to_path_buf()
            }
            _ => Path::new(".").to_path_buf(),
        },
    };
    match std::fs::canonicalize(&root_folder) {
        Ok(canonical_folder) if canonical_folder.is_dir() => {
            Ok(canonical_folder.to_string_lossy().into_owned())
        }
        _ => Err(format!(
            "nphp: the site's root {} is not a folder",
            root_folder.display()
        )),
    }
}

/// A script refused before it runs: a fatal error PHP finds before
/// running (a function declared twice) in PHP's words, on the output, as
/// `php` prints it; anything else in nphp's. Both modes give it the same
/// way: the compiler writes no program for a script that can't run.
fn report_reading_error(script_error: script_error::ScriptError) -> ExitCode {
    if script_error.error_kind == script_error::ErrorKind::DeclarationMistake {
        let fatal_report = script_interpreter::FatalReport::create_static(
            script_error.error_message,
            (
                script_reader::find_canonical_path(&script_error.file_name),
                script_error.line_number,
            ),
        );
        // As the settings say (`error_reporting`, `display_errors`,
        // `log_errors`).
        let own_values = &find_start_settings().own_values;
        let error_level = php_settings::find_error_level(
            own_values[php_settings::OwnSetting::ErrorReporting as usize].as_deref(),
        );
        if error_level & php_messages::E_COMPILE_ERROR != 0 {
            for report_head in script_interpreter::find_show_rule(own_values).find_report_heads() {
                let mut report_text = String::new();
                fatal_report.write_report(report_head, &mut report_text);
                if report_head.is_error_stream() {
                    php_messages::write_error_stream(report_text.as_bytes());
                } else {
                    let mut standard_output = std::io::stdout();
                    let _ = standard_output.write_all(report_text.as_bytes());
                    let _ = standard_output.flush();
                }
            }
        }
    } else {
        eprintln!("{script_error}");
    }
    ExitCode::from(FAILURE_EXIT_CODE)
}

/// Compiler mode: reads the script and writes its program.
fn compile_script_file(compile_options: &CompileOptions) -> ExitCode {
    let (script_path, program_path) = (
        compile_options.script_path.as_str(),
        compile_options.program_path.as_str(),
    );
    if let Err(exit_code) = keep_settings(&compile_options.setting_options) {
        return exit_code;
    }
    let site_root = match find_compile_root(compile_options) {
        Ok(site_root) => site_root,
        Err(root_message) => {
            eprintln!("{root_message}");
            return ExitCode::from(2);
        }
    };
    let compiled_program =
        match read_script_program(Path::new(script_path), script_path, FileReading::ReadOnce)
            .and_then(|mut script_program| {
                report_outside_files(&script_program, &site_root);
                native_compiler::compile_native_program(
                    &mut script_program,
                    &site_root,
                    find_start_settings(),
                )
            }) {
            Ok(compiled_program) => compiled_program,
            Err(script_error) => return report_reading_error(script_error),
        };
    match write_program_file(Path::new(program_path), &compiled_program.program_bytes) {
        Ok(()) => {
            for (extension_name, piece_size) in &compiled_program.extension_sizes {
                // Whoever reads it may have gone.
                let _ = writeln!(
                    std::io::stdout(),
                    "nphp: {program_path} has the extension {extension_name}: {piece_size} bytes"
                );
            }
            ExitCode::SUCCESS
        }
        Err(io_error) => {
            eprintln!("nphp: cannot write the program {program_path}: {io_error}");
            ExitCode::from(FAILURE_EXIT_CODE)
        }
    }
}

/// Says which files are compiled in from outside the site's root: the
/// program keeps their full paths, wherever it runs.
fn report_outside_files(script_program: &script_program::ScriptProgram, site_root: &str) {
    let mut reported_paths: Vec<&str> = Vec::new();
    for script_file in &script_program.file_items {
        let canonical_path = script_file.canonical_path.as_str();
        let site_part = native_compiler::find_site_part(canonical_path, site_root);
        if site_part.starts_with('/') && !reported_paths.contains(&canonical_path) {
            reported_paths.push(canonical_path);
            eprintln!(
                "nphp: {canonical_path} is outside the site's root {site_root}: the program keeps its full path"
            );
        }
    }
}

/// Writes the program, which its owner can run (mode 755).
fn write_program_file(program_path: &Path, program_bytes: &[u8]) -> std::io::Result<()> {
    write_in_pieces(&mut std::fs::File::create(program_path)?, program_bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(program_path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Writes all the bytes, at most [`PROGRAM_WRITE_SIZE`] of them at a time.
fn write_in_pieces(byte_writer: &mut impl Write, written_bytes: &[u8]) -> std::io::Result<()> {
    for byte_piece in written_bytes.chunks(PROGRAM_WRITE_SIZE) {
        byte_writer.write_all(byte_piece)?;
    }
    Ok(())
}

#[cfg(test)]
mod program_file_tests {
    use super::{PROGRAM_WRITE_SIZE, write_in_pieces};

    /// Keeps the bytes it is given, and how many came in each write.
    struct PieceRecorder {
        kept_bytes: Vec<u8>,
        piece_sizes: Vec<usize>,
    }

    impl std::io::Write for PieceRecorder {
        fn write(&mut self, given_bytes: &[u8]) -> std::io::Result<usize> {
            self.kept_bytes.extend_from_slice(given_bytes);
            self.piece_sizes.push(given_bytes.len());
            Ok(given_bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// A program's file goes to the system a page at a time, whatever
    /// its size, and all of it.
    #[test]
    fn write_small_pieces() {
        for byte_count in [
            0,
            1,
            PROGRAM_WRITE_SIZE - 1,
            PROGRAM_WRITE_SIZE,
            PROGRAM_WRITE_SIZE + 1,
            7 * PROGRAM_WRITE_SIZE + 5,
        ] {
            let program_bytes: Vec<u8> = (0..byte_count).map(|index| (index % 251) as u8).collect();
            let mut piece_recorder = PieceRecorder {
                kept_bytes: Vec::new(),
                piece_sizes: Vec::new(),
            };
            write_in_pieces(&mut piece_recorder, &program_bytes).expect("written");
            assert_eq!(piece_recorder.kept_bytes, program_bytes);
            assert_eq!(
                piece_recorder.piece_sizes.len(),
                byte_count.div_ceil(PROGRAM_WRITE_SIZE)
            );
            assert!(
                piece_recorder
                    .piece_sizes
                    .iter()
                    .all(|&piece_size| piece_size <= PROGRAM_WRITE_SIZE)
            );
        }
    }
}
