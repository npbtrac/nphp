//! Running PHP code: a file (`nphp file.php`, `nphp run file.php`), code
//! from `-r`, or a script read from standard input, and linting (`-l`).
//!
//! The code is parsed, compiled to bytecode (`nphp_compiler`) and run by
//! the VM (`nphp_vm`). Output, warnings, errors and the exit code follow
//! PHP's CLI.
//!
//! The compiler doesn't cover the whole language yet. Code that uses
//! something it can't compile stops before running, with
//! [`UNSUPPORTED_EXIT_CODE`] and a message on standard error, so the test
//! runners can tell "not supported yet" apart from "wrong output".

use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;

use nphp_bundle::BundleSetting;
use nphp_bundle::layered_site::{LayeredFileAccess, LayeredSite, SiteLayer, normalize_site_path};
use nphp_bundle::loaded_bundle::LoadedBundle;
use nphp_compiler::bytecode::CompiledScript;
use nphp_ext_api::FileAccess;
use nphp_syntax::PhpVersion;
use nphp_vm::{VmSetting, run_script, run_script_with_file_access};

pub use nphp_sapi::script_preparation::{
    FATAL_EXIT_CODE, PrepareFailure, ScriptSource, UNSUPPORTED_EXIT_CODE, prepare_script,
};

use crate::ini_loading::IniSource;

/// Compiles and runs a script; returns PHP's exit code.
pub fn execute_script_source(
    script_source: &ScriptSource,
    php_version: PhpVersion,
    vm_setting: &VmSetting,
) -> ExitCode {
    execute_script_source_with(script_source, php_version, vm_setting, None)
}

/// [`execute_script_source`] on a file tree of its own (a site's
/// layers), when given one.
pub fn execute_script_source_with(
    script_source: &ScriptSource,
    php_version: PhpVersion,
    vm_setting: &VmSetting,
    file_access: Option<Rc<dyn FileAccess>>,
) -> ExitCode {
    let compiled_script = match prepare_script(
        script_source,
        php_version,
        vm_setting,
        &script_source.script_path,
        &mut std::io::stdout().lock(),
    ) {
        Ok(compiled_script) => compiled_script,
        Err(PrepareFailure::Stopped(exit_code)) => return exit_code,
    };
    run_compiled_script(
        Arc::new(compiled_script),
        &script_source.script_path,
        vm_setting,
        file_access,
    )
}

fn run_compiled_script(
    compiled_script: Arc<CompiledScript>,
    script_path: &str,
    vm_setting: &VmSetting,
    file_access: Option<Rc<dyn FileAccess>>,
) -> ExitCode {
    let mut standard_output = std::io::stdout().lock();
    let run_outcome = match file_access {
        Some(file_access) => run_script_with_file_access(
            compiled_script,
            script_path,
            vm_setting,
            &mut standard_output,
            file_access,
        ),
        None => run_script(
            compiled_script,
            script_path,
            vm_setting,
            &mut standard_output,
        ),
    };
    ExitCode::from(run_outcome.exit_code)
}

/// `nphp run [-n] [-c path] [-d name=value]... [--php 8.5]
/// [--unit-round-trip] [--bundle-round-trip] [--bundle <bundle>]...
/// [--mount <folder>] <file.php> [args...]`: runs a file, like
/// `php file.php args`.
///
/// With `--bundle`, the files come from a site's layers (#20): each
/// bundle, in order, mounted at `--mount` (the current folder by
/// default), over the disk. `--bundle-round-trip` (the bundle check)
/// compiles the script into a bundle of its own, mounted at the script's
/// folder, and runs it from there: a test then gives the same result as
/// a normal run only if running from a bundle changes nothing.
pub fn execute_run_command(arg_item_slice: &[String]) -> ExitCode {
    let mut php_version = PhpVersion::LATEST_VERSION;
    let mut ini_source = IniSource::default();
    let mut is_unit_round_trip = false;
    let mut is_bundle_round_trip = false;
    let mut bundle_path_items: Vec<String> = Vec::new();
    let mut mount_path: Option<String> = None;
    let mut input_path = None;
    let mut script_argument_items: Vec<Vec<u8>> = Vec::new();
    let mut arg_iter = arg_item_slice.iter();
    while let Some(arg_text) = arg_iter.next() {
        match arg_text.as_str() {
            "-n" => ini_source.is_ignored = true,
            // Run every file from a saved and loaded unit (see
            // `nphp_vm::unit_check`).
            "--unit-round-trip" => is_unit_round_trip = true,
            "--bundle-round-trip" => is_bundle_round_trip = true,
            "--settings" => match arg_iter.next() {
                Some(file_path) => {
                    if let Err(error_text) = ini_source.read_setting_option(file_path) {
                        eprintln!("nphp run: {error_text}");
                        return ExitCode::FAILURE;
                    }
                }
                None => {
                    eprintln!("error: --settings needs a value, as in --settings site.json");
                    return ExitCode::from(2);
                }
            },
            "--bundle" | "--mount" => match arg_iter.next() {
                Some(option_value) if arg_text == "--bundle" => {
                    bundle_path_items.push(option_value.clone())
                }
                Some(option_value) => mount_path = Some(option_value.clone()),
                None => {
                    eprintln!("error: {arg_text} needs a value");
                    return ExitCode::from(2);
                }
            },
            "-d" | "-c" => match arg_iter.next() {
                Some(option_value) if arg_text == "-d" => {
                    ini_source.define_items.push(option_value.clone())
                }
                Some(option_value) => ini_source.path_override = Some(option_value.clone()),
                None => {
                    eprintln!("error: {arg_text} needs a value, as in -d display_errors=1");
                    return ExitCode::from(2);
                }
            },
            "--php" => match arg_iter
                .next()
                .and_then(|version_text| PhpVersion::parse_version_text(version_text))
            {
                Some(parsed_version) => php_version = parsed_version,
                None => {
                    crate::report_bad_version();
                    return ExitCode::from(2);
                }
            },
            _ if arg_text.starts_with("-d") && arg_text.len() > 2 => {
                ini_source.define_items.push(arg_text[2..].to_string())
            }
            _ if !arg_text.starts_with('-') => {
                // Like php, everything after the script belongs to the
                // script (its $argv).
                input_path = Some(arg_text.clone());
                script_argument_items = arg_iter
                    .by_ref()
                    .map(|script_argument| script_argument.as_bytes().to_vec())
                    .collect();
                break;
            }
            _ => {
                eprintln!(
                    "error: unexpected argument {arg_text:?}\n\n{}",
                    crate::USAGE_TEXT
                );
                return ExitCode::from(2);
            }
        }
    }
    let Some(input_path) = input_path else {
        eprintln!("{}", crate::USAGE_TEXT);
        return ExitCode::from(2);
    };
    let mut vm_setting = crate::php_cli::create_vm_setting(&ini_source);
    vm_setting.is_unit_round_trip = is_unit_round_trip;
    // The bundle check runs a test with its own settings as a normal run
    // does, which reads `<?` the same whatever `short_open_tag` says; it
    // is the bundled path that is tested, not the settings check.
    let layered_site = if is_bundle_round_trip && bundle_path_items.is_empty() {
        create_round_trip_site(input_path.as_bytes(), php_version)
    } else if bundle_path_items.is_empty() {
        None
    } else {
        match load_layered_site(&bundle_path_items, mount_path.as_deref(), php_version).and_then(
            |layered_site| {
                layered_site
                    .check_compile_setting(&vm_setting.configured_ini_items)
                    .map_err(|bundle_error| bundle_error.to_string())?;
                Ok(layered_site)
            },
        ) {
            Ok(layered_site) => Some(layered_site),
            Err(error_text) => {
                eprintln!("nphp run: {error_text}");
                return ExitCode::FAILURE;
            }
        }
    };
    match layered_site {
        Some(layered_site) => execute_layered_script(
            input_path.as_bytes(),
            &script_argument_items,
            php_version,
            vm_setting,
            layered_site,
        ),
        None => execute_script_file(
            input_path.as_bytes(),
            &script_argument_items,
            php_version,
            vm_setting,
        ),
    }
}

/// The site of `--bundle` and `--mount`: every bundle mounted at the
/// same folder, in order.
pub fn load_layered_site(
    bundle_path_items: &[String],
    mount_path: Option<&str>,
    php_version: PhpVersion,
) -> Result<Arc<LayeredSite>, String> {
    let mount_path = normalize_site_path(std::path::Path::new(mount_path.unwrap_or(".")));
    let expected_setting = BundleSetting::create_current(&php_version.to_string());
    let mut layer_items = Vec::with_capacity(bundle_path_items.len());
    for bundle_path in bundle_path_items {
        let loaded_bundle = LoadedBundle::read_bundle_file(std::path::Path::new(bundle_path))
            .map_err(|bundle_error| bundle_error.to_string())?;
        if let Some(difference_text) =
            expected_setting.describe_difference(loaded_bundle.get_setting())
        {
            return Err(format!(
                "{bundle_path}: the bundle was compiled with {difference_text}; compile it again"
            ));
        }
        layer_items.push(SiteLayer {
            loaded_bundle: Arc::new(loaded_bundle),
            mount_path: mount_path.clone(),
        });
    }
    LayeredSite::create_site(layer_items)
        .map(Arc::new)
        .map_err(|bundle_error| bundle_error.to_string())
}

/// The bundle check's site: the script alone in a bundle, mounted at its
/// folder. `None` (a normal run) when the script can't be read or
/// compiled, so its errors are reported as usual.
fn create_round_trip_site(input_path: &[u8], php_version: PhpVersion) -> Option<Arc<LayeredSite>> {
    use std::os::unix::ffi::OsStrExt;
    let full_path = std::fs::canonicalize(std::ffi::OsStr::from_bytes(input_path)).ok()?;
    let source_code = std::fs::read(&full_path).ok()?;
    let mut parse_result = nphp_syntax::parse_source_with_version(&source_code, php_version);
    if !parse_result.error_items.is_empty() {
        return None;
    }
    if source_code.starts_with(b"#!") {
        parse_result.source_file.skip_shebang_line();
    }
    let compiled_script = nphp_compiler::compile_script(
        &parse_result.source_file,
        &source_code,
        &full_path.to_string_lossy(),
    )
    .ok()?;
    let bundle_setting = BundleSetting::create_current(&php_version.to_string());
    let mut bundle_builder = nphp_bundle::BundleBuilder::new(bundle_setting);
    let file_name = full_path.file_name()?.as_bytes();
    bundle_builder
        .add_script_entry(file_name, source_code, &compiled_script)
        .ok()?;
    let loaded_bundle = LoadedBundle::load_bundle_bytes(
        std::path::Path::new("bundle-round-trip.nphpc"),
        bundle_builder.write_bundle_bytes(),
        nphp_bundle::loaded_bundle::BundleStamp::read_file_stamp(&full_path),
    )
    .ok()?;
    LayeredSite::create_site(vec![SiteLayer {
        loaded_bundle: Arc::new(loaded_bundle),
        mount_path: full_path.parent()?.to_path_buf(),
    }])
    .ok()
    .map(Arc::new)
}

/// Runs a script of a layered site: a bundled script runs its compiled
/// unit, any other is read and compiled as usual; either runs with the
/// site's file tree.
fn execute_layered_script(
    input_path: &[u8],
    script_argument_items: &[Vec<u8>],
    php_version: PhpVersion,
    mut vm_setting: VmSetting,
    layered_site: Arc<LayeredSite>,
) -> ExitCode {
    use std::os::unix::ffi::OsStrExt;
    let file_access: Rc<dyn FileAccess> = Rc::new(LayeredFileAccess::new(layered_site));
    let file_path = std::path::Path::new(std::ffi::OsStr::from_bytes(input_path));
    vm_setting.sapi_request = nphp_vm::script_runner::request_variable::build_cli_request(
        input_path,
        input_path,
        script_argument_items,
    );
    let script_path = match file_access.canonicalize_path(file_path) {
        Ok(full_path) if file_access.is_regular_file(&full_path) => full_path,
        _ => {
            eprintln!(
                "Could not open input file: {}",
                String::from_utf8_lossy(input_path)
            );
            return ExitCode::from(1);
        }
    };
    let script_text = script_path.display().to_string();
    if let Some(compiled_script) = file_access
        .find_precompiled_unit(&script_path)
        .and_then(|precompiled_unit| precompiled_unit.downcast::<CompiledScript>().ok())
    {
        return run_compiled_script(
            compiled_script,
            &script_text,
            &vm_setting,
            Some(file_access),
        );
    }
    let Ok(source_code) = file_access.read_file_bytes(&script_path) else {
        eprintln!(
            "Could not open input file: {}",
            String::from_utf8_lossy(input_path)
        );
        return ExitCode::from(1);
    };
    execute_script_source_with(
        &ScriptSource {
            source_code,
            script_path: script_text,
            skip_shebang: true,
        },
        php_version,
        &vm_setting,
        Some(file_access),
    )
}

/// Runs a script file with its arguments (`php file.php args`).
pub fn execute_script_file(
    input_path: &[u8],
    script_argument_items: &[Vec<u8>],
    php_version: PhpVersion,
    mut vm_setting: VmSetting,
) -> ExitCode {
    use std::os::unix::ffi::OsStrExt;
    let file_path = std::path::Path::new(std::ffi::OsStr::from_bytes(input_path));
    let source_code = match std::fs::read(file_path) {
        Ok(source_code) => source_code,
        Err(_) => {
            // PHP's own message for a missing script.
            eprintln!(
                "Could not open input file: {}",
                String::from_utf8_lossy(input_path)
            );
            return ExitCode::from(1);
        }
    };
    // PHP reports the main script by its full path.
    let script_path = std::fs::canonicalize(file_path)
        .map(|full_path| full_path.display().to_string())
        .unwrap_or_else(|_| String::from_utf8_lossy(input_path).into_owned());
    vm_setting.sapi_request = nphp_vm::script_runner::request_variable::build_cli_request(
        input_path,
        input_path,
        script_argument_items,
    );
    execute_script_source(
        &ScriptSource {
            source_code,
            script_path,
            skip_shebang: true,
        },
        php_version,
        &vm_setting,
    )
}
