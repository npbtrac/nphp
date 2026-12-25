//! Builds the pieces of the runtime compiled programs carry: the one
//! every program carries (`runtime/native_runtime.rs`, at
//! `RUNTIME_ADDRESS`), the one only a program that finds variables
//! or functions by name carries (`runtime/names_runtime.rs`, with its
//! modules, at `NAMES_RUNTIME_ADDRESS`), and the one only a program that
//! uses `eval` carries (`runtime/eval_runtime.rs`: nphp's reader and
//! interpreter, at `EVAL_RUNTIME_ADDRESS`). Each is compiled with the
//! Rust compiler that builds nphp, with no standard library (and
//! `--cfg nphp_runtime`), then linked by `ld` at its
//! address, and turned into the bytes nphp copies into a program
//! (`<piece>.bin` in OUT_DIR). The addresses of their routines go to
//! `native_runtime_symbols.rs`, which nphp includes.
//!
//! It needs `ld`, `objcopy` and `nm` (binutils, which a Linux machine
//! that builds Rust has).

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "src/native_layout.rs"]
#[allow(dead_code)]
mod native_layout;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(nphp_runtime)");
    println!("cargo::rerun-if-changed=used_runtime_functions.txt");
    order_hot_functions();
    for watched_path in [
        "runtime",
        "src/native_layout.rs",
        "src/array_blocks.rs",
        "src/array_paths.rs",
        "src/item_steps.rs",
        "src/slot_paths.rs",
        "src/name_hasher.rs",
        "src/value_rules.rs",
        "src/float_power.rs",
        "src/php_messages.rs",
        "src/php_settings.rs",
        "src/script_clock.rs",
        "src/script_memory.rs",
        "src/php_setting_items.txt",
        "src/source_lexer.rs",
        "src/source_words.rs",
        "src/script_error.rs",
        "src/script_program.rs",
        "src/scope_names.rs",
        "src/path_store.rs",
        "src/eval_code_store.rs",
        "src/included_code.rs",
        "src/small_blocks.rs",
        "src/direct_lexer.rs",
        "src/direct_reader.rs",
        "src/script_reader.rs",
        "src/script_bytecode.rs",
        "src/script_value.rs",
        "src/random_source.rs",
        "src/script_interpreter.rs",
        "src/number_steps.rs",
        "src/php_function_names.txt",
        "src/php_constant_names.txt",
    ] {
        println!("cargo::rerun-if-changed={watched_path}");
    }
    let output_folder = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let mut symbol_text = String::from("// Written by build.rs.\n");
    for (piece_name, piece_address, module_names) in [
        (
            "native_runtime",
            native_layout::RUNTIME_ADDRESS,
            &["site_places", "stop_reports"][..],
        ),
        (
            "names_runtime",
            native_layout::NAMES_RUNTIME_ADDRESS,
            &[
                "variable_names",
                "scope_uses",
                "function_names",
                "named_arguments",
                "constant_names",
            ][..],
        ),
        (
            "eval_runtime",
            native_layout::EVAL_RUNTIME_ADDRESS,
            &["eval_glue"][..],
        ),
    ] {
        build_runtime_piece(
            (piece_name, piece_address, module_names),
            &output_folder,
            &mut symbol_text,
        );
    }
    std::fs::write(output_folder.join("native_runtime_symbols.rs"), symbol_text)
        .expect("OUT_DIR is writable");
}

/// Builds one piece of the runtime, `runtime/<piece_name>.rs` (whose
/// routines are in it and in `runtime/<module_name>.rs` for each of
/// `module_names`), linked at `piece_address`, into `<piece_name>.bin`;
/// adds its routines' addresses to `symbol_text`.
fn build_runtime_piece(
    (piece_name, piece_address, module_names): (&str, u64, &[&str]),
    output_folder: &Path,
    symbol_text: &mut String,
) {
    let rust_compiler = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let library_path = output_folder.join(format!("lib{piece_name}.a"));
    run_tool(
        Command::new(&rust_compiler)
            .args(["--edition", "2024", "--crate-type", "staticlib"])
            .args(["--crate-name", piece_name])
            .args(["--target", "x86_64-unknown-linux-gnu"])
            .args(["--cfg", "nphp_runtime"])
            .args(["-C", "panic=abort", "-C", "opt-level=3"])
            .args(["-C", "relocation-model=static", "-C", "code-model=small"])
            .args([
                "-C",
                "codegen-units=1",
                "-C",
                "lto=fat",
                "-C",
                "debuginfo=0",
            ])
            .args(match piece_name {
                "native_runtime" => &[][..],
                _ => &SMALL_PIECE_FLAGS[..],
            })
            .arg(format!("runtime/{piece_name}.rs"))
            .arg("-o")
            .arg(&library_path),
    );
    let exported_names: Vec<String> = std::iter::once(piece_name)
        .chain(module_names.iter().copied())
        .flat_map(|source_name| list_exported_names(&format!("runtime/{source_name}.rs")))
        .collect();
    let used_text =
        std::fs::read_to_string("used_runtime_functions.txt").expect("used_runtime_functions.txt");
    let script_path = output_folder.join(format!("{piece_name}.ld"));
    std::fs::write(
        &script_path,
        create_linker_script(
            &exported_names[0],
            piece_address,
            &used_text,
            &list_long_texts(&library_path),
        ),
    )
    .expect("OUT_DIR is writable");
    let linked_path = output_folder.join(format!("{piece_name}.elf"));
    let mut link_command = Command::new("ld");
    link_command
        .args([
            "-static",
            "-nostdlib",
            "--gc-sections",
            "--no-warn-rwx-segments",
        ])
        .arg("-T")
        .arg(&script_path)
        .arg("-o")
        .arg(&linked_path);
    for exported_name in &exported_names {
        link_command.arg("-u").arg(exported_name);
    }
    link_command.arg(&library_path);
    run_tool(&mut link_command);
    let image_path = output_folder.join(format!("{piece_name}.bin"));
    run_tool(
        Command::new("objcopy")
            .args(["-O", "binary"])
            .arg(&linked_path)
            .arg(&image_path),
    );
    add_symbol_lines(&linked_path, &exported_names, symbol_text);
}

/// How the pieces for `eval` and for variables found by name are built:
/// for size where size and speed go apart, as they are most of a compiled
/// program and all of it may be in memory. A function is copied into its
/// callers up to 100 of LLVM's cost, or 150 with `#[inline]` (225 and 325
/// as it sets them), and never where the code seldom runs; loops start
/// where they fall. That is some 330 KiB less. What each `eval` calls and
/// takes no more than a few steps has `#[inline(always)]`.
const SMALL_PIECE_FLAGS: [&str; 5] = [
    "-Copt-level=2",
    "-Cllvm-args=-inline-threshold=100",
    "-Cllvm-args=-inlinehint-threshold=150",
    "-Cllvm-args=-inline-cold-callsite-threshold=0",
    "-Cllvm-args=-align-loops=1",
];

/// The line of `used_runtime_functions.txt` after which the functions are
/// not of the script nearest to its memory limit.
const OTHER_FUNCTIONS_MARK: &str = "# Functions only other scripts take:";
/// The size of a text, in bytes, from which it is kept apart.
const LONG_TEXT_SIZE: u64 = 4096;

/// Everything at `piece_address`, in one piece read and run: the
/// constant data, then the code. The runtime has no data it writes (its
/// state is in the program's memory): a section that would need some
/// stops the link.
///
/// The functions of `used_text` (`used_runtime_functions.txt`) come first
/// in the code, right after the constant data, so that a program touches
/// as few pages of the piece as it can. Each function is in a section of
/// its own, and one the piece doesn't have is passed by.
///
/// They start on a page of 4096 bytes, each on a 64-byte line, the
/// processor's unit of code: otherwise where each starts, and with it its
/// time, changes with the constants and the functions before it (compiled
/// `string-joins` took 1% more).
///
/// What a program seldom reads of the constant data comes before the rest,
/// which starts on 64 KiB of its own: Linux maps that much around each
/// page that is read. It is `long_texts` (the names of all of PHP's
/// functions, constants and settings), the tables for numbers with a
/// fraction, and the tables of the functions below
/// [`OTHER_FUNCTIONS_MARK`] in the list.
fn create_linker_script(
    entry_name: &str,
    piece_address: u64,
    used_text: &str,
    long_texts: &[String],
) -> String {
    let used_sections: String = list_used_functions(used_text)
        // One marked cold is in a section of another name.
        .map(|symbol_name| format!("*(.text.{symbol_name} .text.unlikely.{symbol_name}) "))
        .collect();
    let (nearest_text, other_text) = used_text
        .split_once(OTHER_FUNCTIONS_MARK)
        .expect("the list's mark");
    let list_tables = |list_text| -> String {
        list_used_functions(list_text)
            .map(|symbol_name| format!("*(.rodata.{symbol_name} .rodata.unlikely.{symbol_name}) "))
            .collect()
    };
    let (used_values, other_values) = (list_tables(nearest_text), list_tables(other_text));
    let seldom_values: String = long_texts
        .iter()
        .map(|section_name| format!("*({section_name}) "))
        .collect();
    // The piece every program carries has little of it.
    let rodata_alignment = if long_texts.is_empty() { 16 } else { 65536 };
    format!(
        "ENTRY({entry_name})
SECTIONS {{
  . = {piece_address:#x};
  .seldom_rodata : {{ {seldom_values}*(.rodata.*dec2flt* .rodata.*flt2dec* .rodata.*unicode_data*) {other_values}}}
  .rodata ALIGN({rodata_alignment}) : {{ {used_values}*(.rodata .rodata.*) *(.data.rel.ro .data.rel.ro.*) *(.got) *(.got.plt) }}
  .used_text ALIGN(4096) : SUBALIGN(64) {{ {used_sections}}}
  .text : {{ *(.text .text.*) }}
  /DISCARD/ : {{ *(.data .data.*) *(.bss .bss.*) *(COMMON) *(.eh_frame*) *(.gcc_except_table*) *(.comment) *(.note*) *(.debug*) }}
}}
"
    )
}

/// The sections of a library that hold a long text with no name of its own,
/// such as a file `include_str!` put there.
fn list_long_texts(library_path: &Path) -> Vec<String> {
    let section_output = Command::new("readelf")
        .args(["--section-headers", "--wide"])
        .arg(library_path)
        .output()
        .expect("readelf runs");
    // `[Nr] Name Type Address Off Size ...`, with room inside `[ 1]`.
    String::from_utf8_lossy(&section_output.stdout)
        .lines()
        .filter_map(|section_line| {
            let mut line_parts = section_line.split_once(']')?.1.split_whitespace();
            let section_name = line_parts.next()?;
            let section_size = u64::from_str_radix(line_parts.nth(3)?, 16).ok()?;
            (section_name.starts_with(".rodata..Lanon.") && section_size >= LONG_TEXT_SIZE)
                .then(|| section_name.to_string())
        })
        .collect()
}

/// The names of the routines a piece of the runtime exports.
fn list_exported_names(source_path: &str) -> Vec<String> {
    let source_text = std::fs::read_to_string(source_path).expect("the runtime's source");
    source_text
        .split("extern \"C\" fn ")
        .skip(1)
        .filter_map(|after_text| after_text.split('(').next())
        .filter(|routine_name| routine_name.starts_with("nphp_"))
        .map(str::to_string)
        .collect()
}

/// `pub const NPHP_..._ADDRESS: u64 = ...;` for each exported routine
/// of a piece.
fn add_symbol_lines(linked_path: &Path, exported_names: &[String], file_text: &mut String) {
    let symbol_output = Command::new("nm")
        .arg(linked_path)
        .output()
        .expect("nm runs");
    let symbol_text = String::from_utf8_lossy(&symbol_output.stdout);
    for exported_name in exported_names {
        let symbol_address = symbol_text
            .lines()
            .find_map(|symbol_line| {
                let mut line_parts = symbol_line.split_whitespace();
                let address_text = line_parts.next()?;
                let _symbol_kind = line_parts.next()?;
                (line_parts.next()? == exported_name).then_some(address_text)
            })
            .unwrap_or_else(|| panic!("the runtime exports {exported_name}"));
        file_text.push_str(&format!(
            "pub const {}_ADDRESS: u64 = 0x{symbol_address};\n",
            exported_name.to_uppercase()
        ));
    }
}

fn run_tool(tool_command: &mut Command) {
    let tool_status = tool_command
        .status()
        .unwrap_or_else(|run_error| panic!("cannot run {tool_command:?}: {run_error}"));
    assert!(tool_status.success(), "{tool_command:?} failed");
}

/// Gives the linker `hot_functions.txt` for a release build of the nphp
/// program: the functions interpreter mode spends its time in go first in
/// its code, in that order, each where the list says in a 64-byte line,
/// so that a change elsewhere doesn't move them. The functions of
/// `used_functions.txt` come next, so that a script's run touches as few
/// pages of the code as it can. The lists' symbols are those of a release
/// build; a debug build has others, and no list.
fn order_hot_functions() {
    println!("cargo::rerun-if-changed=hot_functions.txt");
    println!("cargo::rerun-if-changed=used_functions.txt");
    let is_release = std::env::var("PROFILE").is_ok_and(|profile_name| profile_name == "release");
    let is_linux_x86 = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os_name| os_name == "linux")
        && std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|arch_name| arch_name == "x86_64");
    if !is_release || !is_linux_x86 {
        return;
    }
    let list_text = std::fs::read_to_string("hot_functions.txt").expect("hot_functions.txt");
    let hot_names = list_text
        .lines()
        .filter(|list_line| !list_line.starts_with('#') && !list_line.trim().is_empty())
        .filter_map(|list_line| list_line.split_whitespace().nth(1));
    let used_text = std::fs::read_to_string("used_functions.txt").expect("used_functions.txt");
    // A name in both lists keeps its place in the first.
    let mut listed_names = std::collections::HashSet::new();
    let symbol_text: String = hot_names
        .chain(list_used_functions(&used_text))
        .filter(|symbol_name| listed_names.insert(*symbol_name))
        .map(|symbol_name| format!("{symbol_name}\n"))
        .collect();
    let order_path = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"))
        .join("hot_function_order.txt");
    std::fs::write(&order_path, symbol_text).expect("the linker's list");
    println!(
        "cargo::rustc-link-arg-bins=-Wl,--symbol-ordering-file={}",
        order_path.display()
    );
    // The code starts on a page of 4096 bytes, so that each function's
    // place in its page is the list's, whatever comes before the code: a
    // loop with a page's end in it takes longer (`for-loops` 3%).
    println!("cargo::rustc-link-arg-bins=-Wl,-z,separate-code");
    // And on 64 KiB, as Linux maps a program's file 64 KiB at a time
    // around each page that is used: where the used functions end in
    // those 64 KiB, and so the memory a script holds, stays the same when
    // what comes before the code grows (epic 34, story 2).
    println!("cargo::rustc-link-arg-bins=-Wl,-z,max-page-size=65536");
    // Another C library has other functions: those it lacks are passed by.
    println!("cargo::rustc-link-arg-bins=-Wl,--no-warn-symbol-ordering");
}

/// The functions a list of used functions names, in its order.
fn list_used_functions(list_text: &str) -> impl Iterator<Item = &str> {
    list_text
        .lines()
        .filter(|list_line| !list_line.starts_with('#') && !list_line.trim().is_empty())
}
