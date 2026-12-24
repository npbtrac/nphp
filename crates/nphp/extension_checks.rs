//! What every extension is checked for when nphp is built (epic 34, story
//! 1; `dev-docs/10-extensions.md`): `build.rs` refuses to build nphp with
//! one that fails, and `tests/extension_interface_test.rs` shows each check
//! failing on a copy of the test extension made to break it. Written
//! once, and run for each extension of `extensions.txt`.
//!
//! What only a run shows (its memory is counted, nothing of a request is
//! seen by the next, the same output in both modes) is in
//! `tests/extension_test.rs`.
//!
//! It needs `ar`, `nm` and `objdump` (binutils).

use std::path::{Path, PathBuf};
use std::process::Command;

/// What an extension may do outside the interface, which the owner
/// approves: `dev-docs/10-extensions.md` says how.
pub const EXCEPTION_LIST_NAME: &str = "extension_exceptions.txt";

/// The parts of a library that a program can write to: an extension has
/// none, so that what it keeps is in the request's memory only.
const WRITABLE_SECTIONS: [&str; 5] = [".data", ".bss", ".tdata", ".tbss", ".ldata"];

/// The instructions that call the system.
const SYSTEM_INSTRUCTIONS: [&str; 4] = ["syscall", "sysenter", "int", "int80"];

/// What the Rust compiler itself calls in code with no library.
const COMPILER_ROUTINES: [&str; 5] = ["memcpy", "memmove", "memset", "memcmp", "bcmp"];

/// What a source may not have: code only one mode has, or that the
/// compiler finds elsewhere.
const REFUSED_WORDS: [&str; 5] = ["cfg", "cfg_attr", "extern", "no_mangle", "link_section"];

/// Checks an extension: its sources in `source_folder` (the crate's own
/// folder), and its library, which the compiler made from them with
/// [`super`]'s options, with the list of the files it read
/// (`dependency_path`). Gives what is wrong, a line for each, none for one
/// that keeps the rules. `scratch_folder` is for the check's own files.
pub fn check_extension(
    library_name: &str,
    source_folder: &Path,
    library_path: &Path,
    dependency_path: &Path,
    scratch_folder: &Path,
) -> Vec<String> {
    let mut found_lines = Vec::new();
    check_manifest(&source_folder.join("Cargo.toml"), &mut found_lines);
    for source_path in list_read_files(dependency_path) {
        let is_own = match (source_path.canonicalize(), source_folder.canonicalize()) {
            (Ok(source_path), Ok(source_folder)) => source_path.starts_with(source_folder),
            _ => false,
        };
        if is_own {
            check_source(&source_path, &mut found_lines);
        } else {
            found_lines.push(format!(
                "it reads {}, which isn't its own",
                source_path.display()
            ));
        }
    }
    for object_path in extract_objects(library_name, library_path, scratch_folder) {
        check_sections(&object_path, &mut found_lines);
        check_named_symbols(&object_path, &mut found_lines);
        check_instructions(&object_path, &mut found_lines);
    }
    found_lines
}

/// The crate depends on the interface alone, and nothing runs when it is
/// built.
fn check_manifest(manifest_path: &Path, found_lines: &mut Vec<String>) {
    let manifest_text = std::fs::read_to_string(manifest_path).unwrap_or_default();
    let mut section_name = "";
    for manifest_line in manifest_text.lines().map(str::trim) {
        if manifest_line.starts_with('[') {
            section_name = manifest_line;
        } else if section_name.contains("dependencies")
            && !manifest_line.is_empty()
            && !manifest_line.starts_with('#')
            && !manifest_line.starts_with("nphp-extension ")
        {
            found_lines.push(format!(
                "it depends on more than nphp-extension: {manifest_line}"
            ));
        }
        if manifest_line.starts_with("build ") || manifest_line.starts_with("build=") {
            found_lines.push(format!("it has a build script: {manifest_line}"));
        }
    }
}

/// The two lines every extension starts with, and none of
/// [`REFUSED_WORDS`] in its code.
fn check_source(source_path: &Path, found_lines: &mut Vec<String>) {
    let source_bytes = std::fs::read(source_path).unwrap_or_default();
    let source_text = String::from_utf8_lossy(&source_bytes);
    if source_path.ends_with("src/lib.rs") {
        for needed_line in ["#![no_std]", "#![forbid(unsafe_code)]"] {
            if !source_text
                .lines()
                .any(|source_line| source_line == needed_line)
            {
                found_lines.push(format!("its source has no line {needed_line}"));
            }
        }
    }
    let is_rust = source_path
        .extension()
        .is_some_and(|name_end| name_end == "rs");
    for (line_index, source_line) in source_text.lines().enumerate() {
        let code_text = source_line.split("//").next().unwrap_or_default();
        let refused_word = code_text
            .split(|letter: char| !letter.is_alphanumeric() && letter != '_')
            .find(|code_word| REFUSED_WORDS.contains(code_word));
        if let Some(refused_word) = refused_word.filter(|_| is_rust) {
            found_lines.push(format!(
                "{}:{}: {refused_word}",
                source_path.display(),
                line_index + 1
            ));
        }
    }
}

/// The files the compiler read, from the list it wrote for `make`.
fn list_read_files(dependency_path: &Path) -> Vec<PathBuf> {
    let dependency_text = std::fs::read_to_string(dependency_path).unwrap_or_default();
    dependency_text
        .lines()
        .filter(|dependency_line| !dependency_line.starts_with('#'))
        .filter_map(|dependency_line| dependency_line.split_once(": "))
        .flat_map(|(_, file_names)| file_names.split_whitespace())
        .map(PathBuf::from)
        .collect()
}

/// The object files of a Rust library: its code, before anything of nphp
/// is linked to it.
fn extract_objects(library_name: &str, library_path: &Path, scratch_folder: &Path) -> Vec<PathBuf> {
    let object_folder = scratch_folder.join(format!("{library_name}_objects"));
    let _ = std::fs::remove_dir_all(&object_folder);
    std::fs::create_dir_all(&object_folder).expect("a folder for the objects");
    let library_path = library_path.canonicalize().expect("the library is built");
    let extract_status = Command::new("ar")
        .arg("x")
        .arg(library_path)
        .current_dir(&object_folder)
        .status()
        .expect("ar runs");
    assert!(extract_status.success(), "ar x {library_name}");
    let object_items: Vec<PathBuf> = std::fs::read_dir(&object_folder)
        .expect("the objects' folder")
        .filter_map(|folder_entry| Some(folder_entry.ok()?.path()))
        .filter(|object_path| {
            object_path
                .extension()
                .is_some_and(|name_end| name_end == "o")
        })
        .collect();
    // With none, the checks would pass whatever the extension does.
    assert!(
        !object_items.is_empty(),
        "{library_name} has no object file"
    );
    object_items
}

fn run_reader(tool_name: &str, tool_options: &[&str], object_path: &Path) -> String {
    let tool_output = Command::new(tool_name)
        .args(tool_options)
        .arg(object_path)
        .output()
        .unwrap_or_else(|run_error| panic!("cannot run {tool_name}: {run_error}"));
    assert!(
        tool_output.status.success(),
        "{tool_name} {}",
        object_path.display()
    );
    String::from_utf8_lossy(&tool_output.stdout).into_owned()
}

/// No place it can write to.
fn check_sections(object_path: &Path, found_lines: &mut Vec<String>) {
    for section_line in run_reader("objdump", &["-h", "-w"], object_path).lines() {
        let mut line_parts = section_line.split_whitespace();
        let (Some(_), Some(section_name), Some(section_size)) =
            (line_parts.next(), line_parts.next(), line_parts.next())
        else {
            continue;
        };
        let is_writable = WRITABLE_SECTIONS.iter().any(|writable_name| {
            section_name
                .strip_prefix(writable_name)
                .is_some_and(|name_end| name_end.is_empty() || name_end.starts_with('.'))
        });
        // Tables of functions are written by the linker alone.
        if is_writable
            && !section_name.starts_with(".data.rel.ro")
            && u64::from_str_radix(section_size, 16) != Ok(0)
        {
            found_lines.push(format!("it has a place to write to: {section_name}"));
        }
    }
}

/// The libraries whose functions it may call: the interface and Rust's
/// `core`, with what the compiler takes from beside it.
const ALLOWED_LIBRARIES: [&str; 3] = ["nphp_extension", "core", "compiler_builtins"];

/// How nphp's side of the interface is named: only the interface can name
/// it, as an extension has no `extern`.
const HOST_NAME_START: &str = "nphp_host_";

/// It names nothing but the interface, Rust's `core`, and what the
/// compiler calls itself.
fn check_named_symbols(object_path: &Path, found_lines: &mut Vec<String>) {
    for symbol_line in run_reader("nm", &["-u"], object_path).lines() {
        let Some(symbol_name) = symbol_line.split_whitespace().nth(1) else {
            continue;
        };
        let is_allowed = COMPILER_ROUTINES.contains(&symbol_name)
            || symbol_name.starts_with(HOST_NAME_START)
            || find_symbol_library(symbol_name)
                .is_some_and(|crate_name| ALLOWED_LIBRARIES.contains(&crate_name));
        if !is_allowed {
            found_lines.push(format!("it calls {symbol_name}, outside the interface"));
        }
    }
}

/// The library a Rust symbol's path starts in: in `_RNvNtCs1a_4core3fmt`,
/// the `C`, a number in letters after `s`, then `core` after its length.
fn find_symbol_library(symbol_name: &str) -> Option<&str> {
    let symbol_path = symbol_name.strip_prefix("_R")?;
    // The letters before it are of the path's kinds, in pairs or alone,
    // with a number for an `impl` (`Xs_`).
    let crate_start = symbol_path.find('C')?;
    let mut crate_text = &symbol_path[crate_start + 1..];
    if let Some(numbered_text) = crate_text.strip_prefix('s') {
        crate_text = numbered_text.split_once('_')?.1;
    }
    let digit_count = crate_text
        .find(|letter: char| !letter.is_ascii_digit())
        .unwrap_or(0);
    let name_length: usize = crate_text[..digit_count].parse().ok()?;
    let name_text = &crate_text[digit_count..];
    name_text
        .strip_prefix('_')
        .unwrap_or(name_text)
        .get(..name_length)
}

/// No call of the system.
fn check_instructions(object_path: &Path, found_lines: &mut Vec<String>) {
    let code_text = run_reader(
        "objdump",
        &["-d", "--no-show-raw-insn", "-M", "intel"],
        object_path,
    );
    for code_line in code_text.lines() {
        let Some((_, instruction_text)) = code_line.split_once(":\t") else {
            continue;
        };
        let instruction_name = instruction_text
            .split_whitespace()
            .next()
            .unwrap_or_default();
        if SYSTEM_INSTRUCTIONS.contains(&instruction_name) {
            found_lines.push(format!("it calls the system: {}", instruction_text.trim()));
        }
    }
}
