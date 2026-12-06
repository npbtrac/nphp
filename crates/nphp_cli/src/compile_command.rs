//! `nphp compile <folder> -o <bundle>`: compiles every PHP file of a
//! folder into one bundle (#20, see `nphp_bundle`).
//!
//! Every file is parsed and compiled as PHP 8.5 would; every error in the
//! folder is reported at once, worded as PHP words it, and then no bundle
//! is written. With `--base <bundle>`, the files the base bundle already
//! holds with the same bytes are left out, so a site's bundle holds only
//! its own files on top of, say, WordPress's; a file the base holds with
//! other bytes is an error, so a changed core file is never hidden. Files
//! that are not PHP are left on disk unless a `--data <pattern>` matches
//! them.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use nphp_bundle::folder_scan::{ScannedFile, scan_folder_files};
use nphp_bundle::path_pattern::PathPattern;
use nphp_bundle::{BundleBuilder, BundleSetting, open_bundle};
use nphp_syntax::PhpVersion;

use crate::ini_loading::IniSource;
use crate::run_command::{PrepareFailure, ScriptSource, prepare_script};

const COMPILE_USAGE_TEXT: &str = "\
usage: nphp compile <folder> -o <bundle> [--base <bundle>] [--data <pattern>]...

Compiles every .php file below <folder> into one bundle file.

  -o, --output <bundle>  The bundle to write
  --base <bundle>        Leave out the files this bundle already holds with
                         the same bytes (a file it holds with other bytes is
                         an error)
  --data <pattern>       Also bundle the other files that match, such as
                         '*.css' (in any folder) or 'wp-content/languages/**'
                         (from the top); they are left on disk otherwise";

/// What `nphp compile` was asked to do.
struct CompileOption {
    folder_path: PathBuf,
    output_path: PathBuf,
    base_path: Option<PathBuf>,
    data_pattern_items: Vec<PathPattern>,
}

/// `nphp compile <folder> -o <bundle> [--base <bundle>] [--data <pattern>]...`
pub fn run_compile_command(arg_items: &[String]) -> ExitCode {
    let compile_option = match parse_compile_option(arg_items) {
        Ok(compile_option) => compile_option,
        Err(exit_code) => return exit_code,
    };
    let php_version = PhpVersion::LATEST_VERSION;
    let bundle_setting = BundleSetting::create_current(&php_version.to_string());

    let base_bytes = match &compile_option.base_path {
        Some(base_path) => match std::fs::read(base_path) {
            Ok(base_bytes) => Some(base_bytes),
            Err(read_error) => {
                eprintln!(
                    "nphp compile: cannot read the base bundle {}: {read_error}",
                    base_path.display()
                );
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };
    let base_view = match &base_bytes {
        Some(base_bytes) => {
            let base_path = compile_option.base_path.as_deref().unwrap_or(Path::new(""));
            match open_bundle(base_bytes)
                .and_then(|base_view| base_view.check_setting(&bundle_setting).map(|_| base_view))
            {
                Ok(base_view) => Some(base_view),
                Err(bundle_error) => {
                    eprintln!(
                        "nphp compile: the base bundle {}: {bundle_error}",
                        base_path.display()
                    );
                    return ExitCode::FAILURE;
                }
            }
        }
        None => None,
    };

    let scanned_file_items = match scan_folder_files(&compile_option.folder_path) {
        Ok(scanned_file_items) => scanned_file_items,
        Err(read_error) => {
            eprintln!(
                "nphp compile: cannot read {}: {read_error}",
                compile_option.folder_path.display()
            );
            return ExitCode::FAILURE;
        }
    };

    let vm_setting = crate::php_cli::create_vm_setting(&IniSource {
        is_ignored: true,
        ..IniSource::default()
    });
    let mut bundle_builder = BundleBuilder::new(bundle_setting);
    let mut failed_count = 0usize;
    let mut script_count = 0usize;
    let mut other_file_count = 0usize;
    let mut base_count = 0usize;
    for scanned_file in &scanned_file_items {
        let is_php_file = scanned_file.is_php_file();
        let is_data_file = !is_php_file
            && compile_option
                .data_pattern_items
                .iter()
                .any(|data_pattern| data_pattern.is_path_match(&scanned_file.relative_path));
        let base_entry = base_view
            .as_ref()
            .and_then(|base_view| base_view.find_entry(&scanned_file.relative_path));
        if !is_php_file && !is_data_file && base_entry.is_none() {
            continue;
        }
        let source_bytes = match std::fs::read(&scanned_file.file_path) {
            Ok(source_bytes) => source_bytes,
            Err(read_error) => {
                eprintln!(
                    "nphp compile: cannot read {}: {read_error}",
                    scanned_file.file_path.display()
                );
                failed_count += 1;
                continue;
            }
        };
        if let Some(base_entry) = base_entry {
            if base_entry.source_bytes == source_bytes.as_slice() {
                base_count += 1;
            } else {
                eprintln!(
                    "nphp compile: {} differs from the same file in the base bundle {}",
                    scanned_file.file_path.display(),
                    compile_option
                        .base_path
                        .as_deref()
                        .unwrap_or(Path::new(""))
                        .display()
                );
                failed_count += 1;
            }
            continue;
        }
        let add_result = if is_php_file {
            match compile_php_file(scanned_file, &source_bytes, php_version, &vm_setting) {
                Some(compiled_script) => {
                    script_count += 1;
                    bundle_builder.add_script_entry(
                        &scanned_file.relative_path,
                        source_bytes,
                        &compiled_script,
                    )
                }
                None => {
                    failed_count += 1;
                    continue;
                }
            }
        } else {
            other_file_count += 1;
            bundle_builder.add_data_entry(&scanned_file.relative_path, source_bytes)
        };
        if let Err(bundle_error) = add_result {
            eprintln!(
                "nphp compile: {}: {bundle_error}",
                scanned_file.file_path.display()
            );
            failed_count += 1;
        }
    }

    if failed_count > 0 {
        eprintln!(
            "nphp compile: {failed_count} file{} with errors; no bundle written",
            if failed_count == 1 { "" } else { "s" }
        );
        return ExitCode::FAILURE;
    }
    let bundle_bytes = bundle_builder.write_bundle_bytes();
    if let Err(write_error) = write_file_atomically(&compile_option.output_path, &bundle_bytes) {
        eprintln!(
            "nphp compile: cannot write {}: {write_error}",
            compile_option.output_path.display()
        );
        return ExitCode::FAILURE;
    }
    let base_note = if compile_option.base_path.is_some() {
        format!(", {base_count} left out as in the base bundle")
    } else {
        String::new()
    };
    eprintln!(
        "nphp compile: {} ({} bytes): {script_count} PHP files, {other_file_count} other files{base_note}",
        compile_option.output_path.display(),
        bundle_bytes.len()
    );
    ExitCode::SUCCESS
}

fn parse_compile_option(arg_items: &[String]) -> Result<CompileOption, ExitCode> {
    let mut folder_path = None;
    let mut output_path = None;
    let mut base_path = None;
    let mut data_pattern_items = Vec::new();
    let mut arg_iter = arg_items.iter();
    while let Some(arg_text) = arg_iter.next() {
        match arg_text.as_str() {
            "-o" | "--output" | "--base" | "--data" => {
                let Some(option_value) = arg_iter.next() else {
                    eprintln!("nphp compile: {arg_text} needs a value\n\n{COMPILE_USAGE_TEXT}");
                    return Err(ExitCode::from(2));
                };
                match arg_text.as_str() {
                    "--base" => base_path = Some(PathBuf::from(option_value)),
                    "--data" => data_pattern_items.push(PathPattern::parse_pattern(option_value)),
                    _ => output_path = Some(PathBuf::from(option_value)),
                }
            }
            "-h" | "--help" => {
                println!("{COMPILE_USAGE_TEXT}");
                return Err(ExitCode::SUCCESS);
            }
            _ if folder_path.is_none() && !arg_text.starts_with('-') => {
                folder_path = Some(PathBuf::from(arg_text))
            }
            _ => {
                eprintln!("nphp compile: unexpected argument {arg_text:?}\n\n{COMPILE_USAGE_TEXT}");
                return Err(ExitCode::from(2));
            }
        }
    }
    match (folder_path, output_path) {
        (Some(folder_path), Some(output_path)) => Ok(CompileOption {
            folder_path,
            output_path,
            base_path,
            data_pattern_items,
        }),
        _ => {
            eprintln!("{COMPILE_USAGE_TEXT}");
            Err(ExitCode::from(2))
        }
    }
}

/// Parses and compiles one PHP file; prints PHP's message for an error.
fn compile_php_file(
    scanned_file: &ScannedFile,
    source_bytes: &[u8],
    php_version: PhpVersion,
    vm_setting: &nphp_vm::VmSetting,
) -> Option<nphp_compiler::bytecode::CompiledScript> {
    let shown_path = scanned_file.file_path.display().to_string();
    let mut message_bytes = Vec::new();
    let prepare_result = prepare_script(
        &ScriptSource {
            source_code: source_bytes.to_vec(),
            script_path: shown_path.clone(),
            skip_shebang: true,
        },
        php_version,
        vm_setting,
        &shown_path,
        &mut message_bytes,
    );
    match prepare_result {
        Ok(compiled_script) => Some(compiled_script),
        Err(PrepareFailure::Stopped(_)) => {
            let message_text = String::from_utf8_lossy(&message_bytes);
            let message_text = message_text.trim_start_matches('\n');
            if !message_text.is_empty() {
                let _ = std::io::stderr().write_all(message_text.as_bytes());
            }
            None
        }
    }
}

/// Writes the file under a temporary name beside it, then renames it, so
/// a server reading the old bundle never sees a half-written one.
fn write_file_atomically(output_path: &Path, file_bytes: &[u8]) -> std::io::Result<()> {
    let mut temporary_name = output_path
        .file_name()
        .map(|file_name| file_name.to_os_string())
        .unwrap_or_default();
    temporary_name.push(format!(".tmp-{}", std::process::id()));
    let temporary_path = output_path.with_file_name(temporary_name);
    let write_result = std::fs::write(&temporary_path, file_bytes)
        .and_then(|_| std::fs::rename(&temporary_path, output_path));
    if write_result.is_err() {
        let _ = std::fs::remove_file(&temporary_path);
    }
    write_result
}
