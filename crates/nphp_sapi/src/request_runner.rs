//! Running a request's script, for every server front end: the compiled
//! unit from the shared cache (or compiled now and kept), the script run
//! from its own folder (php-src's `php_execute_script()`), and after it the
//! uploaded files the script didn't move are deleted.

use std::io::Write;
use std::path::Path;

use nphp_syntax::PhpVersion;
use nphp_vm::{VmSetting, run_script, unit_cache};

use crate::script_preparation::{PrepareFailure, ScriptSource, prepare_script};

/// How a run went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScriptRunOutcome {
    /// The script's top level returned `false` (a router declining a
    /// request under `php -S`).
    pub returned_false: bool,
    /// The script ran (it compiled).
    pub has_run: bool,
    /// PHP's exit status (`exit(3)`, 255 after a fatal error).
    pub exit_code: u8,
}

/// Runs the script at `script_path` with `vm_setting` (its request and
/// response already set), its output going to `output_writer`. The file
/// is read first: when it can't be, nothing runs and the error comes
/// back. With `is_changing_dir`, the script runs from its own folder (not
/// the router of `php -S`, whose path may be relative); the working folder
/// is put back afterwards, as php-src does.
pub fn run_script_file(
    script_path: &Path,
    vm_setting: &VmSetting,
    output_writer: &mut dyn Write,
    is_changing_dir: bool,
) -> std::io::Result<ScriptRunOutcome> {
    let script_text = script_path.display().to_string();
    let (cached_unit, file_stamp) = unit_cache::find_cached_unit(script_path);
    let source_code = match cached_unit {
        Some(_) => Vec::new(),
        None => std::fs::read(script_path)?,
    };
    let saved_dir = std::env::current_dir().ok();
    if is_changing_dir && let Some(script_dir) = script_path.parent() {
        let _ = std::env::set_current_dir(script_dir);
    }
    nphp_ext_api::nphp_runtime::allocation_counter::reset_peak_size();
    let prepared_script = match cached_unit {
        Some(compiled_script) => Ok(compiled_script),
        None => {
            let script_source = ScriptSource {
                source_code,
                script_path: script_text.clone(),
                skip_shebang: true,
            };
            match unit_cache::measure_unit_size(|| {
                prepare_script(
                    &script_source,
                    PhpVersion::LATEST_VERSION,
                    vm_setting,
                    &script_text,
                    output_writer,
                )
                .map(std::sync::Arc::new)
            }) {
                (Ok(compiled_script), unit_size) => {
                    if let Some(file_stamp) = file_stamp {
                        unit_cache::store_cached_unit(
                            script_path,
                            file_stamp,
                            compiled_script.clone(),
                            unit_size,
                        );
                    }
                    Ok(compiled_script)
                }
                (Err(PrepareFailure::Stopped(_)), _) => Err(()),
            }
        }
    };
    let mut run_outcome = ScriptRunOutcome {
        exit_code: 255,
        ..ScriptRunOutcome::default()
    };
    if let Ok(compiled_script) = prepared_script {
        let script_outcome = run_script(compiled_script, &script_text, vm_setting, output_writer);
        run_outcome = ScriptRunOutcome {
            returned_false: script_outcome.returned_false,
            has_run: true,
            exit_code: script_outcome.exit_code,
        };
    }
    let _ = output_writer.flush();
    if is_changing_dir && let Some(saved_dir) = saved_dir {
        let _ = std::env::set_current_dir(saved_dir);
    }
    delete_uploaded_files(vm_setting);
    Ok(run_outcome)
}

/// Runs code that isn't a file (php-cgi's standard input), named
/// `script_name` in messages.
pub fn run_script_code(
    source_code: Vec<u8>,
    script_name: &str,
    vm_setting: &VmSetting,
    output_writer: &mut dyn Write,
) -> ScriptRunOutcome {
    let script_source = ScriptSource {
        source_code,
        script_path: script_name.to_string(),
        skip_shebang: true,
    };
    let mut run_outcome = ScriptRunOutcome {
        exit_code: 255,
        ..ScriptRunOutcome::default()
    };
    if let Ok(compiled_script) = prepare_script(
        &script_source,
        PhpVersion::LATEST_VERSION,
        vm_setting,
        script_name,
        output_writer,
    ) {
        let script_outcome = run_script(
            std::sync::Arc::new(compiled_script),
            script_name,
            vm_setting,
            output_writer,
        );
        run_outcome = ScriptRunOutcome {
            returned_false: script_outcome.returned_false,
            has_run: true,
            exit_code: script_outcome.exit_code,
        };
    }
    let _ = output_writer.flush();
    delete_uploaded_files(vm_setting);
    run_outcome
}

/// php-src's `destroy_uploaded_files_hash()`: the uploads the script left
/// in the temporary folder are deleted.
pub fn delete_uploaded_files(vm_setting: &VmSetting) {
    use std::os::unix::ffi::OsStrExt;
    for uploaded_path in &vm_setting.sapi_response.borrow().uploaded_path_items {
        let _ = std::fs::remove_file(std::ffi::OsStr::from_bytes(uploaded_path));
    }
}

/// C's `strerror()` for an error: "Permission denied", without Rust's
/// "(os error 13)".
pub fn describe_os_error(io_error: &std::io::Error) -> String {
    let error_text = io_error.to_string();
    match error_text.find(" (os error") {
        Some(suffix_index) => error_text[..suffix_index].to_string(),
        None => error_text,
    }
}
