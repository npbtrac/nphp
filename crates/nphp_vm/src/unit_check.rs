//! The save-and-load check (`nphp run --unit-round-trip`).
//!
//! Each file (and `eval` code) is compiled under a made-up path, saved to
//! bytes, loaded back and only then run, at its real path. A test then
//! gives the same result as a normal run only if the bytecode holds no
//! file paths and nothing is lost by saving it: what a site compiled ahead
//! of time into a bundle needs (#20).

use nphp_compiler::bytecode::CompiledScript;
use nphp_compiler::unit_file::{UnitSetting, load_compiled_script, save_compiled_script};
use nphp_compiler::{CompileError, compile_script};
use nphp_syntax::syntax_tree::SourceFile;

/// The path a unit is compiled under in the check; it must not show up
/// anywhere when the unit runs.
const ORIGIN_PATH: &str = "/nphp-unit-check/origin.php";

/// Compiles a file; with `is_round_trip`, through a saved and loaded unit.
pub fn compile_unit(
    source_file: &SourceFile,
    source_code: &[u8],
    unit_path: &str,
    is_round_trip: bool,
) -> Result<CompiledScript, CompileError> {
    if !is_round_trip {
        return compile_script(source_file, source_code, unit_path);
    }
    // A compile error names the real path, so it comes from a normal
    // compile.
    let Ok(compiled_script) = compile_script(source_file, source_code, ORIGIN_PATH) else {
        return compile_script(source_file, source_code, unit_path);
    };
    let unit_setting = UnitSetting::create_current("8.5");
    let unit_bytes = save_compiled_script(&compiled_script, &unit_setting);
    match load_compiled_script(&unit_bytes, &unit_setting) {
        Ok(loaded_script) if loaded_script == compiled_script => Ok(loaded_script),
        Ok(_) => Err(CompileError::Unsupported {
            feature_name: "a unit that loads back differently (save-and-load check)".to_string(),
            line_number: 0,
        }),
        Err(format_error) => Err(CompileError::Unsupported {
            feature_name: format!(
                "a unit that doesn't load back ({}) (save-and-load check)",
                format_error.error_message
            ),
            line_number: 0,
        }),
    }
}
