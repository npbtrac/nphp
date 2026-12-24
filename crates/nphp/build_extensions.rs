//! Builds nphp's extensions (`extensions.txt`; epic 34, story 1) for
//! compiled programs, each as a piece of the runtime of its own, and
//! writes the lists of them that nphp includes.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::{extension_checks, native_layout, run_tool};

/// A line of `extensions.txt`.
pub struct ListedExtension {
    /// The library of its crate.
    pub library_name: String,
    /// Its folder in `crates/extensions`.
    folder_name: String,
    /// Its name as PHP writes it.
    php_name: String,
}

/// The extensions this nphp has: those for tests only when they are asked
/// for (`--features test-extensions`).
pub fn read_extension_list() -> Vec<ListedExtension> {
    println!("cargo::rerun-if-changed=extensions.txt");
    let has_test_extensions = std::env::var_os("CARGO_FEATURE_TEST_EXTENSIONS").is_some();
    let list_text = std::fs::read_to_string("extensions.txt").expect("extensions.txt");
    list_text
        .lines()
        .filter(|list_line| !list_line.starts_with('#') && !list_line.is_empty())
        .filter_map(|list_line| {
            let mut line_parts = list_line.splitn(4, ' ');
            let mut take_part = || {
                line_parts
                    .next()
                    .unwrap_or_else(|| panic!("extensions.txt: {list_line}"))
                    .to_string()
            };
            let (library_name, folder_name) = (take_part(), take_part());
            let is_listed = match take_part().as_str() {
                "released" => true,
                "tests" => has_test_extensions,
                _ => panic!("extensions.txt: {list_line}"),
            };
            let php_name = take_part();
            is_listed.then_some(ListedExtension {
                library_name,
                folder_name,
                php_name,
            })
        })
        .collect()
}

/// Writes `extension_list.rs`, for `extension_registry.rs`, and
/// `loaded_extensions.rs`, from `loaded_extensions.txt`.
pub fn write_extension_lists(extension_items: &[ListedExtension], output_folder: &Path) {
    println!("cargo::rerun-if-changed=loaded_extensions.txt");
    let library_names: Vec<&str> = extension_items
        .iter()
        .map(|listed_extension| listed_extension.library_name.as_str())
        .collect();
    write_output(
        &output_folder.join("extension_list.rs"),
        &format!("list_extensions! {{ {} }}\n", library_names.join(" ")),
    );
    let order_text =
        std::fs::read_to_string("loaded_extensions.txt").expect("loaded_extensions.txt");
    let mut loaded_text = String::from("// Written by build.rs.\n&[\n");
    let mut add_extension = |php_name: &str, names_text: &str| {
        loaded_text.push_str(&format!(
            "LoadedExtension {{ extension_name: {php_name:?}, function_names: {names_text} }},\n"
        ));
    };
    let create_names = |listed_extension: &ListedExtension| {
        format!(
            "&const {{ list_function_names::<{0}::ExtensionEntry, {{ <{0}::ExtensionEntry as Extension>::FUNCTION_ITEMS.len() }}>() }}",
            listed_extension.library_name
        )
    };
    let mut ordered_names = Vec::new();
    for order_line in order_text
        .lines()
        .filter(|order_line| !order_line.starts_with('#'))
    {
        let (php_name, own_names) = order_line.split_once(": ").unwrap_or((order_line, ""));
        ordered_names.push(php_name);
        let listed_extension = extension_items
            .iter()
            .find(|listed_extension| listed_extension.php_name == php_name);
        if !own_names.is_empty() {
            let own_items: Vec<&str> = own_names.split(' ').collect();
            add_extension(php_name, &format!("&{own_items:?}"));
        } else if let Some(listed_extension) = listed_extension {
            add_extension(php_name, &create_names(listed_extension));
        }
    }
    // One PHP doesn't have (the tests').
    for listed_extension in extension_items {
        if !ordered_names.contains(&listed_extension.php_name.as_str()) {
            add_extension(&listed_extension.php_name, &create_names(listed_extension));
        }
    }
    loaded_text.push_str("]\n");
    write_output(&output_folder.join("loaded_extensions.rs"), &loaded_text);
}

/// Builds the interface and each extension for compiled programs, as Rust
/// libraries: where each is, by its name.
pub fn build_extension_libraries(
    extension_items: &[ListedExtension],
    output_folder: &Path,
) -> Vec<(String, PathBuf)> {
    let interface_folder = Path::new("../nphp-extension");
    println!("cargo::rerun-if-changed={}", interface_folder.display());
    let interface_path = output_folder.join("libnphp_extension.rlib");
    build_library(
        "nphp_extension",
        &interface_folder.join("src/lib.rs"),
        &interface_path,
        &[],
    );
    let mut library_items = vec![("nphp_extension".to_string(), interface_path)];
    for listed_extension in extension_items {
        let source_folder = Path::new("../extensions").join(&listed_extension.folder_name);
        println!("cargo::rerun-if-changed={}", source_folder.display());
        let library_path = output_folder.join(format!("lib{}.rlib", listed_extension.library_name));
        let dependency_path = library_path.with_extension("d");
        // The interface alone: an extension that names anything else
        // doesn't build.
        build_library(
            &listed_extension.library_name,
            &source_folder.join("src/lib.rs"),
            &library_path,
            &library_items[..1],
        );
        let found_lines = extension_checks::check_extension(
            &listed_extension.library_name,
            &source_folder,
            &library_path,
            &dependency_path,
            output_folder,
        );
        refuse_unlisted_lines(&listed_extension.php_name, &found_lines);
        library_items.push((listed_extension.library_name.clone(), library_path));
    }
    library_items
}

/// Stops the build for what an extension does outside the interface, but
/// for what the list of exceptions has, which the owner approved.
fn refuse_unlisted_lines(php_name: &str, found_lines: &[String]) {
    let list_name = extension_checks::EXCEPTION_LIST_NAME;
    println!("cargo::rerun-if-changed={list_name}");
    let list_text = std::fs::read_to_string(list_name).expect("the list of exceptions");
    let unlisted_lines: Vec<&String> = found_lines
        .iter()
        .filter(|found_line| {
            let exception_start = format!("{php_name}: {found_line} -- ");
            !list_text
                .lines()
                .any(|list_line| list_line.starts_with(&exception_start))
        })
        .collect();
    assert!(
        unlisted_lines.is_empty(),
        "the extension {php_name} reaches outside the interface \
         (dev-docs/10-extensions.md): {unlisted_lines:#?}"
    );
}

fn build_library(
    library_name: &str,
    source_path: &Path,
    library_path: &Path,
    linked_items: &[(String, PathBuf)],
) {
    let rust_compiler = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let mut library_command = Command::new(rust_compiler);
    library_command
        .args(["--edition", "2024", "--crate-type", "rlib"])
        .args(["--crate-name", library_name])
        .args(super::RUNTIME_OPTIONS)
        .arg(source_path)
        .arg("-o")
        .arg(library_path)
        // The files it read, for the checks.
        .arg(format!(
            "--emit=link,dep-info={}",
            library_path.with_extension("d").display()
        ));
    add_linked_libraries(&mut library_command, linked_items);
    run_tool(&mut library_command);
}

/// `--extern` for each library.
pub fn add_linked_libraries(rust_command: &mut Command, linked_items: &[(String, PathBuf)]) {
    for (library_name, library_path) in linked_items {
        rust_command
            .arg("--extern")
            .arg(format!("{library_name}={}", library_path.display()));
    }
}

fn write_output(output_path: &Path, output_text: &str) {
    std::fs::write(output_path, output_text).expect("OUT_DIR is writable");
}

/// The names of the extensions' pieces start so, each with the name of its
/// library after it; all have one source.
pub const PIECE_PREFIX: &str = "extension_runtime_";
pub const PIECE_SOURCE: &str = "extension_runtime";
/// In a piece, the table of its short entries.
const SHORT_ENTRIES_NAME: &str = "NPHP_SHORT_ENTRIES";

/// Builds the piece of each extension; gives the text of
/// `extension_pieces.rs`, for `extension_pieces.rs` of nphp: a
/// `CompiledPiece` for each.
pub fn build_extension_pieces(
    extension_items: &[ListedExtension],
    library_items: &[(String, PathBuf)],
    output_folder: &Path,
) -> String {
    let mut pieces_text = String::from("// Written by build.rs.\n&[\n");
    for (extension_index, listed_extension) in extension_items.iter().enumerate() {
        let library_name = &listed_extension.library_name;
        let piece_name = format!("{PIECE_PREFIX}{library_name}");
        let piece_address = find_piece_address(extension_index);
        assert!(
            (extension_index as u64) < native_layout::MOST_EXTENSIONS,
            "no room for more extensions"
        );
        let mut linked_items = library_items.to_vec();
        let own_library = library_items
            .iter()
            .find(|(linked_name, _)| linked_name == library_name)
            .expect("each extension has a library");
        linked_items.push(("piece_extension".to_string(), own_library.1.clone()));
        let mut symbol_text = String::new();
        super::build_runtime_piece(
            (&piece_name, piece_address, &[], true),
            &linked_items,
            output_folder,
            &mut symbol_text,
        );
        let find_symbol = |symbol_name: &str| {
            let line_start = format!("pub const {symbol_name}: u64 = ");
            symbol_text
                .lines()
                .find_map(|symbol_line| symbol_line.strip_prefix(line_start.as_str()))
                .and_then(|address_text| address_text.strip_suffix(';'))
                .expect("the piece has its routines")
        };
        let find_address = |routine_name: &str| find_symbol(&format!("{routine_name}_ADDRESS"));
        let find_part = |part_name: &str| {
            find_symbol(&format!("{part_name}_{}", piece_name.to_uppercase()))
        };
        pieces_text.push_str(&format!(
            "CompiledPiece {{
    piece_bytes: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{piece_name}.bin\")),
    piece_address: {piece_address:#x},
    values_end: {},
    code_address: {},
    entries_address: {},
    slots_address: {},
    ask_address: {},
}},\n",
            find_part("NPHP_VALUES_END"),
            find_part("NPHP_CODE_START"),
            find_address(SHORT_ENTRIES_NAME),
            find_address("NPHP_CALL_EXTENSION_SLOTS"),
            find_address("NPHP_ASK_EXTENSION"),
        ));
    }
    pieces_text.push_str("]\n");
    pieces_text
}

/// Where the piece of the extension `extension_index` is in a program.
fn find_piece_address(extension_index: usize) -> u64 {
    native_layout::EXTENSION_PIECES_ADDRESS
        + native_layout::EXTENSION_PIECE_SIZE * extension_index as u64
}
