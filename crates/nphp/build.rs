//! Builds the pieces of the runtime compiled programs carry: the one
//! every program carries (`runtime/native_runtime.rs`, at
//! `RUNTIME_ADDRESS`), the one only a program that finds variables
//! or functions by name carries (`runtime/names_runtime.rs`, with its
//! modules, at `NAMES_RUNTIME_ADDRESS`), the one only a program that can
//! call a function on numbers carries (`runtime/numbers_runtime.rs`, at
//! `NUMBERS_RUNTIME_ADDRESS`), the one only a program that can call a
//! function on arrays carries (`runtime/arrays_runtime.rs`, at
//! `ARRAYS_RUNTIME_ADDRESS`), and the one only a program that
//! uses `eval` carries (`runtime/eval_runtime.rs`: nphp's reader and
//! interpreter, at `EVAL_RUNTIME_ADDRESS`). Each is compiled with the
//! Rust compiler that builds nphp, with no standard library (and
//! `--cfg nphp_runtime`), then linked by `ld` at its
//! address, and turned into the bytes nphp copies into a program
//! (`<piece>.bin` in OUT_DIR). The addresses of their routines go to
//! `native_runtime_symbols.rs`, which nphp includes. The pieces that only
//! some programs carry are in two parts, mapped apart: the constant data,
//! only read, and the code (`create_linker_script`).
//!
//! It needs `ld`, `objcopy`, `nm`, `ar` and `objdump` (binutils, which a Linux machine
//! that builds Rust has).

use std::path::{Path, PathBuf};
use std::process::Command;

mod build_extensions;
mod extension_checks;
mod library_builds;
#[path = "src/native_layout.rs"]
#[allow(dead_code)]
mod native_layout;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(nphp_runtime)");
    println!("cargo::rustc-check-cfg=cfg(nphp_borrows_lists)");
    println!("cargo::rustc-check-cfg=cfg(nphp_takes_spares)");
    println!("cargo::rustc-check-cfg=cfg(nphp_shares_writers)");
    println!("cargo::rustc-check-cfg=cfg(nphp_lacks_arrays)");
    println!("cargo::rustc-check-cfg=cfg(nphp_lacks_numbers)");
    println!("cargo::rustc-check-cfg=cfg(nphp_lacks_texts)");
    println!("cargo::rerun-if-changed=used_runtime_functions.txt");
    println!("cargo::rerun-if-changed=runtime_profile.profdata");
    println!("cargo::rerun-if-changed=hot_runtime_functions.txt");
    println!("cargo::rerun-if-env-changed={COUNTING_VARIABLE}");
    order_hot_functions();
    let output_folder = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let extension_items = build_extensions::read_extension_list();
    build_extensions::write_extension_lists(&extension_items, &output_folder);
    let library_items =
        build_extensions::build_extension_libraries(&extension_items, &output_folder);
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
                "closure_calls",
                "function_names",
                "named_arguments",
                "constant_names",
            ][..],
        ),
        (
            "numbers_runtime",
            native_layout::NUMBERS_RUNTIME_ADDRESS,
            &[][..],
        ),
        (
            "arrays_runtime",
            native_layout::ARRAYS_RUNTIME_ADDRESS,
            &[][..],
        ),
        (
            "texts_runtime",
            native_layout::TEXTS_RUNTIME_ADDRESS,
            &[][..],
        ),
        (
            "types_runtime",
            native_layout::TYPES_RUNTIME_ADDRESS,
            &["type_checks"][..],
        ),
        (
            "eval_runtime",
            native_layout::EVAL_RUNTIME_ADDRESS,
            &["eval_glue"][..],
        ),
    ] {
        build_runtime_piece(
            (piece_name, piece_address, module_names),
            // Code from `eval` needs the names the extensions have.
            if piece_name == "eval_runtime" {
                &library_items
            } else {
                &[]
            },
            &output_folder,
            &mut symbol_text,
        );
    }
    let extension_text =
        build_extensions::build_extension_pieces(&extension_items, &library_items, &output_folder);
    std::fs::write(output_folder.join("extension_pieces.rs"), extension_text)
        .expect("OUT_DIR is writable");
    std::fs::write(output_folder.join("native_runtime_symbols.rs"), symbol_text)
        .expect("OUT_DIR is writable");
}

/// Builds one piece of the runtime, `runtime/<piece_name>.rs` (whose
/// routines are in it and in `runtime/<module_name>.rs` for each of
/// `module_names`), linked at `piece_address`, into `<piece_name>.bin`;
/// adds its routines' addresses to `symbol_text`, and where its constant data
/// ends and its code starts.
fn build_runtime_piece(
    (piece_name, piece_address, module_names): (&str, u64, &[&str]),
    linked_items: &[(String, PathBuf)],
    output_folder: &Path,
    symbol_text: &mut String,
) {
    let rust_compiler = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let library_path = output_folder.join(format!("lib{piece_name}.a"));
    let source_list_path = output_folder.join(format!("{piece_name}.d"));
    // Those of the extensions have one source.
    let source_name = if piece_name.starts_with(build_extensions::PIECE_PREFIX) {
        build_extensions::PIECE_SOURCE
    } else {
        piece_name
    };
    let borrows_lists = piece_name == "eval_runtime";
    let used_text =
        std::fs::read_to_string("used_runtime_functions.txt").expect("used_runtime_functions.txt");
    let hot_text =
        std::fs::read_to_string("hot_runtime_functions.txt").expect("hot_runtime_functions.txt");
    let mut library_command = Command::new(&rust_compiler);
    library_command
        .args(["--edition", "2024", "--crate-type", "staticlib"])
        .args(["--crate-name", piece_name])
        .args(library_builds::RUNTIME_OPTIONS)
        .args(["-C", "lto=fat"])
        .args(match piece_name {
            "eval_runtime" => &[
                "--cfg",
                "nphp_borrows_lists",
                "--cfg",
                "nphp_shares_writers",
            ][..],
            "arrays_runtime" => &["--cfg", "nphp_takes_spares", "--cfg", "nphp_lacks_texts"],
            "texts_runtime" => &["--cfg", "nphp_lacks_arrays"],
            // The other pieces have none of PHP's functions on arrays, nor
            // of those that print or format, and this one has none on
            // numbers either.
            "native_runtime" => &[
                "--cfg",
                "nphp_lacks_arrays",
                "--cfg",
                "nphp_lacks_numbers",
                "--cfg",
                "nphp_lacks_texts",
            ],
            _ => &["--cfg", "nphp_lacks_arrays", "--cfg", "nphp_lacks_texts"],
        })
        .arg(format!("runtime/{source_name}.rs"))
        .arg(format!("--emit=link={}", library_path.display()))
        .arg(format!("--emit=dep-info={}", source_list_path.display()));
    // The compiler makes the functions no measured script runs small, not
    // fast: more than a third of the code of the piece for `eval` is theirs.
    // So does it those that read and compile code, which run once for each
    // form of code. Not in the pieces of extensions: the list is of the
    // runtime's functions, and one of Rust's library that is rare there may
    // be an extension's hottest.
    if source_name != build_extensions::PIECE_SOURCE {
        let size_path = output_folder.join(format!("{piece_name}_small.csv"));
        let (measured_text, rare_text) = split_used_text(&used_text);
        let hot_names: std::collections::HashSet<&str> = list_used_functions(&hot_text).collect();
        let rare_lines = list_used_functions(rare_text)
            .filter(|symbol_name| !hot_names.contains(symbol_name))
            .map(|symbol_name| format!("{symbol_name},minsize\n"));
        // The compiler shares what several functions have in common
        // ([`SMALL_PIECE_FLAGS`]), but not of those a loop runs: a call for
        // a few instructions takes longer than they do.
        let measured_names = list_used_functions(measured_text)
            .filter(|symbol_name| !hot_names.contains(symbol_name))
            .chain(list_used_functions(&hot_text));
        let measured_lines = measured_names.map(|symbol_name| {
            let attribute_name = if reads_code(symbol_name) {
                "minsize"
            } else {
                "nooutline"
            };
            format!("{symbol_name},{attribute_name}\n")
        });
        // Nor are rare functions copied into others, unless that is no larger
        // than the call: 50 KiB less in the piece for `eval`.
        let copied_lines = list_used_functions(rare_text)
            .filter(|_| piece_name == "eval_runtime")
            .filter(|symbol_name| {
                !COPIED_NAMES
                    .iter()
                    .any(|copied_name| symbol_name.contains(copied_name))
            })
            .map(|symbol_name| {
                format!("{symbol_name},function-inline-threshold={RARE_COPY_COST}\n")
            });
        let size_lines: String = rare_lines
            .chain(measured_lines)
            .chain(copied_lines)
            .collect();
        std::fs::write(&size_path, size_lines).expect("OUT_DIR is writable");
        library_command.arg("-C").arg(format!(
            "llvm-args=-forceattrs-csv-path={}",
            size_path.display()
        ));
    }
    // Blocks in the order with the fewest jumps taken: programs are smaller
    // and a little faster with it.
    library_command.args(["-C", "llvm-args=-enable-ext-tsp-block-placement"]);
    let counts_runs = std::env::var_os(COUNTING_VARIABLE).is_some();
    if PROFILED_PIECES.contains(&piece_name) {
        library_command.args(PROFILE_FLAGS);
        library_command.args(if counts_runs {
            ["-Cprofile-generate", "-Cllvm-args=-disable-vp"]
        } else {
            [
                "-Cprofile-use=runtime_profile.profdata",
                "-Cllvm-args=-no-pgo-warn-mismatch",
            ]
        });
    }
    let copied_size = match piece_name {
        "eval_runtime" => Some(100),
        "names_runtime" => Some(50),
        _ => None,
    };
    if let Some(copied_size) = copied_size {
        library_command.arg(format!("-Cllvm-args=-inline-threshold={copied_size}"));
    }
    if matches!(
        piece_name,
        "native_runtime" | "types_runtime" | "eval_runtime" | "names_runtime"
    ) {
        library_command.args(SMALL_PIECE_FLAGS);
    }
    if piece_name == "native_runtime" {
        library_command.arg(FEWER_TABLES_FLAG);
    }
    library_builds::add_linked_libraries(&mut library_command, linked_items);
    run_tool(&mut library_command);
    watch_source_files(&source_list_path, output_folder);
    let exported_names: Vec<String> = std::iter::once(source_name)
        .chain(module_names.iter().copied())
        .flat_map(|source_name| list_exported_names(&format!("runtime/{source_name}.rs")))
        .collect();
    let script_path = output_folder.join(format!("{piece_name}.ld"));
    std::fs::write(
        &script_path,
        create_linker_script(
            piece_name,
            &exported_names[0],
            piece_address,
            (&hot_text, &used_text),
            &list_section_names(&library_path),
        ) + &if counts_runs {
            create_counter_sections(piece_name)
        } else {
            String::new()
        },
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
    // The lists of names are once in a program: the piece for `eval` reads
    // those of the piece for names, which was linked before it and which
    // every program with `eval` carries.
    if piece_name == "names_runtime" {
        for list_name in LIST_NAMES {
            link_command.arg("-u").arg(list_name);
        }
    }
    if counts_runs {
        // No runtime for the counts: the script reads them.
        link_command.arg("--defsym=__llvm_profile_runtime=0");
    }
    if borrows_lists {
        let names_path = output_folder.join("names_runtime.elf");
        for (list_name, list_address) in LIST_NAMES
            .iter()
            .zip(find_symbol_items(&names_path, &LIST_NAMES))
        {
            link_command.arg(format!("--defsym={list_name}=0x{list_address}"));
        }
    }
    link_command.arg(&library_path);
    run_tool(&mut link_command);
    let image_path = output_folder.join(format!("{piece_name}.bin"));
    run_tool(
        Command::new("objcopy")
            .args(["-O", "binary", "--remove-section=.nphp_count*"])
            .arg(&linked_path)
            .arg(&image_path),
    );
    add_symbol_lines(&linked_path, &exported_names, "ADDRESS", symbol_text);
    let part_names = [VALUES_END_NAME, CODE_START_NAME].map(String::from);
    add_symbol_lines(
        &linked_path,
        &part_names,
        &piece_name.to_uppercase(),
        symbol_text,
    );
}

/// Has cargo build the pieces again when a file one is made from changes:
/// those the compiler wrote to `source_list_path`, a line `<path>:` each.
/// The files this build writes itself are not among them.
fn watch_source_files(source_list_path: &Path, output_folder: &Path) {
    let list_text = std::fs::read_to_string(source_list_path).expect("the compiler's list");
    for source_path in list_text
        .lines()
        .filter_map(|list_line| list_line.strip_suffix(':'))
        .filter(|source_path| !Path::new(source_path).starts_with(output_folder))
    {
        println!("cargo::rerun-if-changed={source_path}");
    }
}

/// The parts of the names of the functions that only PHP's functions on
/// strings take, and those that build or change an array: late code of the
/// piece for `eval` ([`create_late_section`]).
const LATE_NAMES: [&str; 14] = [
    "14array_builders",
    "11value_sorts",
    "14text_functions",
    "12text_formats",
    "10text_scans",
    "14value_printers",
    "10text_maker",
    "10text_cells",
    "10text_parts",
    "12text_changes",
    "10text_codes",
    "10text_lists",
    "13text_searches",
    "15give_text_value",
];

/// The modules and functions of the piece for `eval` that read and compile
/// code, as the names in the compiled code have them.
const READING_NAMES: [&str; 24] = [
    "eval_runtime12source_words",
    "eval_runtime12source_lexer",
    "eval_runtime12direct_lexer",
    "eval_runtime13script_reader",
    "eval_runtime14script_program",
    "eval_runtime15script_bytecode",
    "eval_runtime16shared_variables",
    "eval_runtime12program_walk",
    // Of the interpreter, what makes the steps of the code before it runs.
    "16create_run_block",
    "16prepare_bytecode",
    "11add_program",
    "16find_number_step",
    "17add_light_program",
    "9PartialEq2eq",
    // What an `eval` or an include does before that.
    "9keep_code",
    "13read_new_code",
    "18find_included_code",
    "8add_name",
    "15free_spare_room",
    "17list_step_numbers",
    "15eval_code_store",
    "20share_call_arguments",
    // The steps no loop has a quicker way for.
    "16run_general_step",
    // And what it left in variables, once it ran.
    "17split_left_values",
];

/// More for the pieces for `eval` and for names, which are most of a
/// compiled program with `eval`, and in CI all their code is in its
/// memory: a function isn't copied to where the code seldom runs, loops
/// start where they fall, and instructions that several functions have in
/// common are there once (`machine-outliner`, 65 KiB less with `eval`), but
/// for the functions a measured loop runs. In the piece for names only small
/// functions are copied into their callers, and those marked `#[inline]`:
/// PHP's messages and settings take about 4% longer with it
/// (`script-epic-16.php`), and a program with `eval` is 60 KiB smaller.
/// The piece for `eval` copies somewhat larger ones too: 45 KiB less than
/// with the compiler's own limit, and an `eval` takes 3% longer.
const SMALL_PIECE_FLAGS: [&str; 4] = [
    "-Cllvm-args=-enable-machine-outliner=always",
    "-Cllvm-args=-machine-outliner-reruns=2",
    "-Cllvm-args=-inline-cold-callsite-threshold=0",
    "-Cllvm-args=-align-loops=1",
];

/// For the piece every program has: a choice of four ways is made with
/// compares, and no table of 32 bytes in the program's constant data, of
/// which there were 25.
const FEWER_TABLES_FLAG: &str = "-Cllvm-args=-min-jump-table-entries=5";

/// The most a rare function may cost, as the compiler counts it, to be
/// copied into another function of the piece for `eval`: its own limit where
/// it makes code small, which `-inline-threshold` puts out of use.
const RARE_COPY_COST: u32 = 5;

/// The small functions that count as rare only because the measured loops
/// have copies of them, as the names in the compiled code have them: an
/// `eval` of new code takes 8% longer when it calls them.
const COPIED_NAMES: [&str; 6] = [
    "15try_allocate_in",
    "7dealloc",
    "9view_cell",
    "7RefCell",
    "9drop_glue",
    "20copy_from_slice_impl",
];

/// Set for a build whose compiled programs count how often each branch of
/// the runtime is taken, for `write_runtime_profile.py`: only that script
/// can run them, which gives them the memory for the counts.
const COUNTING_VARIABLE: &str = "NPHP_COUNTS_RUNTIME";

/// The pieces built with a profile, in the order of their counts in memory.
/// Not the one for `eval`, which is made small: with a profile the compiler
/// took 14 GiB of memory for it.
const PROFILED_PIECES: [&str; 6] = [
    "native_runtime",
    "names_runtime",
    "numbers_runtime",
    "arrays_runtime",
    "types_runtime",
    "texts_runtime",
];

/// How the pieces with a profile are compiled, and those that count for it.
/// By itself the compiler copies functions into their callers before it
/// reads the profile, and then, whatever their size, where the profile says
/// that a call runs often: the piece for names was 45 KiB larger, the one
/// every program has 13 KiB, and neither was faster for it.
///
/// The parts of a function no measured run took go in a section of their
/// own ([`create_linker_script`]).
const PROFILE_FLAGS: [&str; 4] = [
    "-Cllvm-args=-enable-split-machine-functions",
    "-Cllvm-args=-disable-preinline",
    "-Cllvm-args=-inline-enable-cost-benefit-analysis=false",
    "-Cllvm-args=-hot-callsite-threshold=325",
];

/// More of the linker's script for such a build: where the counts of a
/// piece are, and what says whose they are, which only the script reads.
fn create_counter_sections(piece_name: &str) -> String {
    let Some(piece_index) = PROFILED_PIECES
        .iter()
        .position(|profiled_name| *profiled_name == piece_name)
    else {
        return String::new();
    };
    let counts_address = 0x6000_0000 + piece_index * 0x100_0000;
    let data_address = 0x6800_0000 + piece_index * 0x100_0000;
    format!(
        "SECTIONS {{
  .nphp_counts {counts_address:#x} : {{ *(__llvm_prf_cnts) }}
  .nphp_count_data {data_address:#x} : {{ *(__llvm_prf_data) }}
  .nphp_count_names : {{ *(__llvm_prf_names) }}
}}
"
    )
}

/// The lists of PHP's names the piece for names has (`src/name_lists.rs`).
const LIST_NAMES: [&str; 3] = [
    "NPHP_FUNCTION_NAMES",
    "NPHP_CONSTANT_NAMES",
    "NPHP_SETTING_ITEMS",
];

/// In the linker's script: where the constant data of a piece ends, and
/// where its code starts.
const VALUES_END_NAME: &str = "nphp_values_end";
const CODE_START_NAME: &str = "nphp_code_start";

/// Everything at `piece_address`, in one piece: the constant data, then
/// the code. A program maps them apart, and can't run the constant data.
/// The runtime has no data it writes (its state is in the program's
/// memory): a section that would need some stops the link.
///
/// The functions of `used_text` (`used_runtime_functions.txt`) come first
/// in the code, right after the constant data, so that a program touches
/// as few pages of the piece as it can. Each function is in a section of
/// its own, and one the piece doesn't have is passed by.
///
/// Large tables that few programs read (`link_section = ".far_rodata"`)
/// come first of the constant data, away from what the used functions
/// read: Linux maps 64 KiB around each page that is touched. So do the
/// tables the compiler made for functions no measured script runs
/// ([`list_idle_tables`]). Those of the functions that the script nearest
/// to its memory limit takes come last, with PHP's names of functions, so
/// that it holds one stretch of the constant data and not all of it
/// ([`list_near_functions`]).
///
/// The used functions start on a page of 4096 bytes, each on a 64-byte line, the
/// processor's unit of code: otherwise where each starts, and with it its
/// time, changes with the constants and the functions before it (compiled
/// `string-joins` took 1% more). Those of the piece for `eval` start on 32
/// bytes: closer together they take 64 KiB less memory in a program that
/// includes files, and no more time.
///
/// First of those are the functions `hot_text` (`hot_runtime_functions.txt`)
/// lists, those the loop of one script runs together. The processor finds
/// decoded code by the last 12 bits of its address, and has room for 16
/// entries for each line of 64 bytes in them: hot code spread over the piece
/// leaves some places empty and asks too much of others. For the same reason
/// the parts of a function that no measured run took are not in it, but after
/// all used functions, one right after the other (`.text.split`).
///
/// The functions the list has after its line `# rare`, which no measured
/// loop runs, come after those, one right after the other: they are made
/// small, and a start on 16 bytes took 7 KiB of the piece for `eval`.
///
/// Before them are those the list doesn't have ([`list_new_sections`]).
///
/// Between the two, just as close together, are the functions that read and
/// compile code ([`READING_NAMES`]), made small too, and what functions
/// have in common ([`SMALL_PIECE_FLAGS`]), most of it a few instructions.
fn create_linker_script(
    piece_name: &str,
    entry_name: &str,
    piece_address: u64,
    (hot_text, used_text): (&str, &str),
    section_names: &[String],
) -> String {
    let (measured_text, rare_text) = split_used_text(used_text);
    let list_sections = |list_text: &str, takes_name: &dyn Fn(&str) -> bool| -> String {
        list_used_functions(list_text)
            .filter(|symbol_name| takes_name(symbol_name))
            // One marked cold, or that the profile says runs most, is in a
            // section of another name. Of two with one name, the compiler
            // numbers one, anew in each build.
            .map(|symbol_name| {
                let plain_name = cut_copy_number(symbol_name);
                format!(
                    "*(.text.{plain_name} .text.{plain_name}.[0-9]* .text.unlikely.{plain_name} \
                     .text.unlikely.{plain_name}.[0-9]* .text.hot.{plain_name} \
                     .text.hot.{plain_name}.[0-9]*) "
                )
            })
            .collect()
    };
    // The first statement a section matches takes it: those of hot
    // functions come before the rest.
    let used_sections = list_sections(hot_text, &|_| true)
        + &list_sections(measured_text, &|symbol_name| !reads_code(symbol_name));
    let reading_sections = list_sections(measured_text, &reads_code);
    let rare_sections = list_sections(rare_text, &|_| true);
    let new_sections = match piece_name {
        "eval_runtime" | "names_runtime" => list_new_sections(section_names, used_text),
        _ => String::new(),
    };
    let list_tables = |symbol_names: &[&str]| -> String {
        symbol_names
            .iter()
            .map(|symbol_name| format!("*(.rodata.{symbol_name}) "))
            .collect()
    };
    let measured_names: Vec<&str> = list_used_functions(measured_text).collect();
    let value_tables = match piece_name {
        // Every program has it, and its other tables end just before a
        // page does: nothing is won there.
        "native_runtime" => list_tables(&measured_names),
        _ => {
            let near_names = list_near_functions(used_text);
            let far_names: Vec<&str> = measured_names
                .iter()
                .copied()
                .filter(|symbol_name| !near_names.contains(symbol_name))
                .collect();
            let table_users = [&measured_names[..], &near_names[..]].concat();
            format!(
                "*(.far_rodata .far_rodata.constants .far_rodata.settings) {}{}\
                 *(.rodata.str* .rodata..Lanon.*) {}",
                list_idle_tables(section_names, &table_users),
                list_tables(&far_names),
                list_tables(&near_names),
            )
        }
    };
    let (late_section, late_rule) = match piece_name {
        "eval_runtime" => (
            create_late_section(),
            "NOCROSSREFS_TO(.late_text .used_text .reading_text .shared_text .rare_text .text)\n",
        ),
        _ => (String::new(), ""),
    };
    // The piece for `eval` has many functions, whose ends would leave
    // 9 KiB empty among those an included file takes.
    let function_unit = if piece_name == "eval_runtime" { 32 } else { 64 };
    format!(
        "ENTRY({entry_name})
SECTIONS {{
  . = {piece_address:#x};
  .rodata : {{ {value_tables}*(.rodata .rodata.*) *(.far_rodata .far_rodata.*) *(.data.rel.ro .data.rel.ro.*) *(.got) *(.got.plt) }}
{late_section}  {VALUES_END_NAME} = .;
  . = ALIGN(4096);
  {CODE_START_NAME} = .;
  .used_text : SUBALIGN({function_unit}) {{ {used_sections}}}
  .split_text : SUBALIGN(1) {{ *(.text.split.*) }}
  .reading_text : SUBALIGN(1) {{ {reading_sections}}}
  .shared_text : SUBALIGN(1) {{ *(.text.OUTLINED_FUNCTION_*) }}
  .rare_text ALIGN(64) : SUBALIGN(1) {{ {new_sections}{rare_sections}}}
  .gate_text : {{ *(.gate_text) }}
  .text : {{ *(.text .text.*) }}
  /DISCARD/ : {{ *(.data .data.*) *(.bss .bss.*) *(COMMON) *(.eh_frame*) *(.gcc_except_table*) *(.comment) *(.note*) *(.debug*) }}
}}
{late_rule}"
    )
}

/// The part of the linker script of the piece for `eval` that puts the code
/// of [`LATE_NAMES`] at the end of its constant data, which a program can't
/// run until `runtime/late_code.rs` opens it. A call of it from code that
/// doesn't is an error of the linker.
fn create_late_section() -> String {
    let late_sections: String = LATE_NAMES
        .iter()
        .map(|module_name| format!("*(.text.*{module_name}* .text.unlikely.*{module_name}*) "))
        .collect();
    format!(
        "  nphp_late_start = . & ~4095;
  .late_text : SUBALIGN(1) {{ {late_sections}}}
  . = ALIGN(4096);
  nphp_late_end = .;
"
    )
}

/// Whether a function of the runtime is one of [`READING_NAMES`].
fn reads_code(symbol_name: &str) -> bool {
    READING_NAMES
        .iter()
        .any(|module_name| symbol_name.contains(module_name))
}

/// The names of the sections of a library's object files, each once.
fn list_section_names(library_path: &Path) -> Vec<String> {
    let section_output = Command::new("readelf")
        .args(["--section-headers", "--wide"])
        .arg(library_path)
        .output()
        .expect("readelf runs");
    let mut found_names = std::collections::HashSet::new();
    String::from_utf8_lossy(&section_output.stdout)
        .lines()
        // `  [ 5] .text.name PROGBITS ...`
        .filter_map(|section_line| section_line.split_once("] ")?.1.split_whitespace().next())
        .filter(|section_name| found_names.insert(section_name.to_string()))
        .map(str::to_string)
        .collect()
}

/// The functions that the script nearest to its memory limit takes: those
/// before the line `# far` in each part of `used_text`.
fn list_near_functions(used_text: &str) -> Vec<&str> {
    let (measured_text, rare_text) = split_used_text(used_text);
    [measured_text, rare_text]
        .into_iter()
        .flat_map(|part_text| {
            let near_text = part_text
                .split_once("\n# far")
                .map_or("", |(near_text, _)| near_text);
            list_used_functions(near_text)
        })
        .collect()
}

/// The sections of the tables that stand away from what the used
/// functions read: those of functions not among `table_users`, and
/// core's table for floats written with many digits, `..._128`: 10 KiB few
/// scripts read.
fn list_idle_tables(section_names: &[String], table_users: &[&str]) -> String {
    let used_names: std::collections::HashSet<&str> = table_users
        .iter()
        .map(|symbol_name| cut_copy_number(symbol_name))
        .collect();
    let function_names: std::collections::HashSet<&str> = section_names
        .iter()
        .filter_map(|section_name| section_name.strip_prefix(".text."))
        .map(cut_cold_mark)
        .collect();
    section_names
        .iter()
        .filter(|section_name| {
            section_name
                .strip_prefix(".rodata.")
                .map(cut_cold_mark)
                .is_some_and(|table_name| {
                    table_name.ends_with("_128")
                        || function_names.contains(table_name)
                            && !used_names.contains(cut_copy_number(table_name))
                })
        })
        .map(|section_name| format!("*({section_name}) "))
        .collect()
}

/// The sections of the functions `used_text` doesn't have, in either part:
/// this build has them and the one the list was written for had not. The
/// linker would put them after all others, where one that runs holds 64 KiB
/// more of the program in memory.
fn list_new_sections(section_names: &[String], used_text: &str) -> String {
    let listed_names: std::collections::HashSet<&str> = list_used_functions(used_text)
        .map(cut_copy_number)
        .collect();
    section_names
        .iter()
        .filter(|section_name| {
            section_name
                .strip_prefix(".text.")
                .map(cut_cold_mark)
                .is_some_and(|symbol_name| {
                    !symbol_name.starts_with("OUTLINED_FUNCTION_")
                        && !listed_names.contains(cut_copy_number(symbol_name))
                })
        })
        .map(|section_name| format!("*({section_name}) "))
        .collect()
}

/// A section's name without the mark of one for code that seldom runs.
fn cut_cold_mark(symbol_name: &str) -> &str {
    symbol_name
        .strip_prefix("unlikely.")
        .or_else(|| symbol_name.strip_prefix("hot."))
        .or_else(|| symbol_name.strip_prefix("split."))
        .unwrap_or(symbol_name)
}

/// `used_runtime_functions.txt` in its two parts: the functions measured
/// loops run, and after its line `# rare` the others.
fn split_used_text(used_text: &str) -> (&str, &str) {
    let (measured_text, rare_text) = used_text.split_once("\n# rare").unwrap_or((used_text, ""));
    // The end of the mark's own line isn't a name.
    (
        measured_text,
        rare_text.split_once('\n').map_or("", |(_, rest)| rest),
    )
}

/// The names of the routines and tables a piece of the runtime exports.
fn list_exported_names(source_path: &str) -> Vec<String> {
    let source_text = std::fs::read_to_string(source_path).expect("the runtime's source");
    source_text
        .split("extern \"C\" fn ")
        .skip(1)
        .filter_map(|after_text| after_text.split('(').next())
        .filter(|routine_name| routine_name.starts_with("nphp_"))
        .chain(
            source_text
                .split("#[unsafe(no_mangle)]\npub static ")
                .skip(1)
                .filter_map(|after_text| after_text.split(':').next()),
        )
        .map(str::to_string)
        .collect()
}

/// `pub const NPHP_..._<name_end>: u64 = ...;` for each exported routine
/// of a piece, or another symbol of it.
fn add_symbol_lines(
    linked_path: &Path,
    exported_names: &[String],
    name_end: &str,
    file_text: &mut String,
) {
    for (exported_name, symbol_address) in exported_names
        .iter()
        .zip(find_symbol_items(linked_path, exported_names))
    {
        file_text.push_str(&format!(
            "pub const {}_{name_end}: u64 = 0x{symbol_address};\n",
            exported_name.to_uppercase()
        ));
    }
}

/// The address of each of `symbol_names` in a linked piece, as hexadecimal
/// digits.
fn find_symbol_items(linked_path: &Path, symbol_names: &[impl AsRef<str>]) -> Vec<String> {
    let symbol_output = Command::new("nm")
        .arg(linked_path)
        .output()
        .expect("nm runs");
    let symbol_text = String::from_utf8_lossy(&symbol_output.stdout);
    symbol_names
        .iter()
        .map(|symbol_name| {
            let symbol_name = symbol_name.as_ref();
            symbol_text
                .lines()
                .find_map(|symbol_line| {
                    let mut line_parts = symbol_line.split_whitespace();
                    let address_text = line_parts.next()?;
                    let _symbol_kind = line_parts.next()?;
                    (line_parts.next()? == symbol_name).then(|| address_text.to_string())
                })
                .unwrap_or_else(|| panic!("the runtime exports {symbol_name}"))
        })
        .collect()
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

/// A symbol's name without the number the compiler puts after one of two
/// functions with the same name (`....2903`).
fn cut_copy_number(symbol_name: &str) -> &str {
    match symbol_name.rsplit_once('.') {
        Some((plain_name, copy_number))
            if !copy_number.is_empty()
                && copy_number
                    .bytes()
                    .all(|name_byte| name_byte.is_ascii_digit()) =>
        {
            plain_name
        }
        _ => symbol_name,
    }
}

/// The functions a list of used functions names, in its order.
fn list_used_functions(list_text: &str) -> impl Iterator<Item = &str> {
    list_text
        .lines()
        .filter(|list_line| !list_line.starts_with('#') && !list_line.trim().is_empty())
}
