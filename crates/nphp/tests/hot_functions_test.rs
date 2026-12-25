//! A release build of nphp starts each function `hot_functions.txt` lists
//! where the list says in a 64-byte line of code, and has each pad the
//! list puts between them: build.rs gives the list to the linker, which
//! ignores a symbol the build doesn't have. A function that changed size,
//! a new name or one put in its caller makes this fail; then write the
//! list again (`crates/nphp/write_hot_functions.py`, as the list says).
//!
//! It checks too that most functions of `used_functions.txt` and
//! `used_runtime_functions.txt`, which stand together so that a script
//! holds less of the program's file in memory, are in the build: each one
//! that got another name is out of its place, and costs memory.
//!
//! A debug build has other symbols, so it runs only when asked, on a
//! release build (CI does this on every pull request):
//!
//! ```text
//! cargo test --release --test hot_functions_test -- --ignored
//! ```
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::collections::HashMap;

/// The size of a 64-bit ELF section header, and of a symbol.
const SECTION_HEADER_SIZE: usize = 64;
const SYMBOL_ENTRY_SIZE: usize = 24;
/// `SHT_SYMTAB`: the section of the static symbols.
const SYMBOL_TABLE_TYPE: u32 = 2;

#[test]
#[ignore = "checks a release build: run with --release --ignored"]
fn keep_hot_functions_in_place() {
    if cfg!(debug_assertions) {
        panic!("run with --release: the list has a release build's symbols");
    }
    let program_bytes = std::fs::read(env!("CARGO_BIN_EXE_nphp")).expect("the nphp program");
    let symbol_addresses = read_symbol_addresses(&program_bytes);
    let list_text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("hot_functions.txt"),
    )
    .expect("hot_functions.txt");
    let list_items: Vec<(&str, &str)> = list_text
        .lines()
        .filter(|list_line| !list_line.starts_with('#') && !list_line.trim().is_empty())
        .map(|list_line| list_line.split_once(' ').expect("an offset and a name"))
        .collect();
    // The list starts `.text`: its first symbol is where it starts.
    let text_start = list_items
        .first()
        .and_then(|(_, symbol_name)| symbol_addresses.get(*symbol_name))
        .copied()
        .unwrap_or(0);
    let mut failure_items = Vec::new();
    for &(line_offset, symbol_name) in &list_items {
        match symbol_addresses.get(symbol_name) {
            None => failure_items.push(format!("not in the build: {symbol_name}")),
            Some(&symbol_address) => {
                // Below 64, an offset in a line of code; from 64 up, in a
                // page of 4096 bytes from the list's start, `.text`'s.
                if let Ok(wanted_offset) = line_offset.parse::<u64>() {
                    let (unit_size, unit_start) = if wanted_offset < 64 {
                        (64, 0)
                    } else {
                        (4096, text_start)
                    };
                    let found_offset = (symbol_address - unit_start) % unit_size;
                    if found_offset != wanted_offset {
                        failure_items.push(format!(
                            "{symbol_name} starts {found_offset} bytes into its {unit_size} bytes, not {wanted_offset}"
                        ));
                    }
                }
            }
        }
    }
    assert!(
        failure_items.is_empty(),
        "write hot_functions.txt again (crates/nphp/write_hot_functions.py):\n{}",
        failure_items.join("\n")
    );
}

/// The fewest functions of a list of used ones a build may have, of 100:
/// a few come and go with each change.
const FEWEST_LISTED_PERCENT: usize = 90;

#[test]
#[ignore = "checks a release build: run with --release --ignored"]
fn keep_used_functions_together() {
    if cfg!(debug_assertions) {
        panic!("run with --release: the lists have a release build's symbols");
    }
    let output_folder = std::path::Path::new(env!("OUT_DIR"));
    let piece_paths = [
        "native_runtime",
        "names_runtime",
        "types_runtime",
        "eval_runtime",
    ]
    .map(|piece_name| output_folder.join(format!("{piece_name}.elf")));
    for (list_name, own_mark, program_paths) in [
        (
            "used_functions.txt",
            "4nphp",
            &[std::path::PathBuf::from(env!("CARGO_BIN_EXE_nphp"))][..],
        ),
        ("used_runtime_functions.txt", "_runtime", &piece_paths[..]),
    ] {
        let mut symbol_addresses = HashMap::new();
        for program_path in program_paths {
            let program_bytes = std::fs::read(program_path).expect("the program");
            symbol_addresses.extend(read_symbol_addresses(&program_bytes));
        }
        let list_text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(list_name),
        )
        .expect("the list");
        // Another machine's C library has other functions.
        let own_names: Vec<&str> = list_text
            .lines()
            .filter(|list_line| !list_line.starts_with('#') && list_line.contains(own_mark))
            .collect();
        let found_count = own_names
            .iter()
            .filter(|symbol_name| symbol_addresses.contains_key(**symbol_name))
            .count();
        println!(
            "{list_name}: {found_count} of {} in the build",
            own_names.len()
        );
        assert!(own_names.len() > 100, "{list_name} is a list");
        assert!(
            found_count * 100 >= own_names.len() * FEWEST_LISTED_PERCENT,
            "{list_name}: only {found_count} of {} are in the build; write it again \
             (crates/nphp/write_used_functions.py)",
            own_names.len()
        );
    }
}

/// Each symbol's address in the `.symtab` of a 64-bit little-endian ELF.
fn read_symbol_addresses(program_bytes: &[u8]) -> HashMap<String, u64> {
    let read_number = |byte_offset: usize, byte_count: usize| {
        program_bytes[byte_offset..byte_offset + byte_count]
            .iter()
            .rev()
            .fold(0u64, |number_value, &number_byte| {
                number_value << 8 | u64::from(number_byte)
            })
    };
    let header_offset = read_number(0x28, 8) as usize;
    let header_count = read_number(0x3C, 2) as usize;
    let find_header = |header_index: usize| header_offset + header_index * SECTION_HEADER_SIZE;
    let mut symbol_addresses = HashMap::new();
    for header_index in 0..header_count {
        let table_header = find_header(header_index);
        if read_number(table_header + 4, 4) as u32 != SYMBOL_TABLE_TYPE {
            continue;
        }
        let table_offset = read_number(table_header + 0x18, 8) as usize;
        let table_size = read_number(table_header + 0x20, 8) as usize;
        let name_header = find_header(read_number(table_header + 0x28, 4) as usize);
        let name_offset = read_number(name_header + 0x18, 8) as usize;
        for symbol_offset in (table_offset..table_offset + table_size).step_by(SYMBOL_ENTRY_SIZE) {
            let name_start = name_offset + read_number(symbol_offset, 4) as usize;
            let name_length = program_bytes[name_start..]
                .iter()
                .position(|&name_byte| name_byte == 0)
                .expect("a name ends");
            let symbol_name =
                String::from_utf8_lossy(&program_bytes[name_start..name_start + name_length]);
            symbol_addresses.insert(symbol_name.into_owned(), read_number(symbol_offset + 8, 8));
        }
    }
    symbol_addresses
}
