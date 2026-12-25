//! How a Rust library of the compiled runtime is made: by `build.rs`, and
//! by the test that shows the checks of extensions at work
//! (`tests/extension_interface_test.rs`).

use std::path::{Path, PathBuf};
use std::process::Command;

/// How every library of the runtime is compiled.
pub const RUNTIME_OPTIONS: [&str; 16] = [
    "--target",
    "x86_64-unknown-linux-gnu",
    "--cfg",
    "nphp_runtime",
    "-C",
    "panic=abort",
    "-C",
    "opt-level=3",
    "-C",
    "relocation-model=static",
    "-C",
    "code-model=small",
    "-C",
    "codegen-units=1",
    "-C",
    "debuginfo=0",
];

/// The Rust compiler's command for a library of one crate, which can name
/// `linked_items` alone, with the list of the files it reads beside it
/// (`.d`).
pub fn create_library_command(
    library_name: &str,
    source_path: &Path,
    library_path: &Path,
    linked_items: &[(String, PathBuf)],
) -> Command {
    let rust_compiler = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let mut library_command = Command::new(rust_compiler);
    library_command
        .args(["--edition", "2024", "--crate-type", "rlib"])
        .args(["--crate-name", library_name])
        .args(RUNTIME_OPTIONS)
        .arg(source_path)
        .arg("-o")
        .arg(library_path)
        .arg(format!(
            "--emit=link,dep-info={}",
            library_path.with_extension("d").display()
        ));
    add_linked_libraries(&mut library_command, linked_items);
    library_command
}

/// `--extern` for each library.
pub fn add_linked_libraries(rust_command: &mut Command, linked_items: &[(String, PathBuf)]) {
    for (library_name, library_path) in linked_items {
        rust_command
            .arg("--extern")
            .arg(format!("{library_name}={}", library_path.display()));
    }
}
