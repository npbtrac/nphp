//! What an extension can reach (epic 34, story 1; dev-docs/10-extensions.md):
//! the kept list of all the interface offers, and the checks of an
//! extension's sources and built code, each shown at work on a copy of the
//! test extension made to break it. nphp's build runs those checks for
//! every extension it has (`build_extensions.rs`). What only a run shows is
//! in `extension_test.rs`.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

#[path = "../extension_checks.rs"]
#[allow(dead_code)]
mod extension_checks;
#[path = "../library_builds.rs"]
mod library_builds;

use std::path::{Path, PathBuf};
use std::process::Command;

/// The kept list, from the crate's folder.
const INTERFACE_LIST_NAME: &str = "extension_interface.txt";

fn find_crate_folder() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The items other code can name in a source `rustfmt` wrote: a line for
/// each, its container before it.
struct ItemReader {
    source_name: String,
    /// The first line of the item at the start of a line around this one,
    /// when its own items can be named; `None` in anything else.
    container_text: Option<String>,
    /// `doc(hidden)`: nphp's side, for which an extension has no use.
    is_hidden: bool,
    is_test_code: bool,
    is_container_hidden: bool,
    found_items: Vec<String>,
}

impl ItemReader {
    fn read_items(source_name: &str, source_text: &str) -> Vec<String> {
        let mut item_reader = ItemReader {
            source_name: source_name.to_string(),
            container_text: None,
            is_hidden: false,
            is_test_code: false,
            is_container_hidden: false,
            found_items: Vec::new(),
        };
        let mut source_lines = source_text.lines();
        while let Some(source_line) = source_lines.next() {
            let code_text = source_line.trim();
            let indent_width = source_line.len() - source_line.trim_start().len();
            if indent_width > 4 || code_text.is_empty() || code_text.starts_with("//") {
                continue;
            }
            if code_text.starts_with("#[") || code_text.starts_with("#![") {
                item_reader.is_hidden |= code_text == "#[doc(hidden)]";
                item_reader.is_test_code |= code_text == "#[cfg(test)]";
                continue;
            }
            if indent_width == 0 && code_text.starts_with('}') {
                item_reader.container_text = None;
                item_reader.is_container_hidden = false;
                continue;
            }
            let is_listed = if indent_width == 0 {
                code_text.starts_with("pub ")
                    || code_text.starts_with("impl")
                    || code_text.starts_with("declare_routines!")
            } else {
                item_reader.is_member(code_text)
            };
            if is_listed {
                item_reader.take_item(indent_width, code_text, &mut source_lines);
            }
            item_reader.is_hidden = false;
            item_reader.is_test_code = false;
        }
        item_reader.found_items
    }

    /// Whether a line in a container starts an item of its own that can be
    /// named: in a `pub enum`, a `pub trait` and `impl Trait for` all can.
    fn is_member(&self, code_text: &str) -> bool {
        let Some(container_text) = &self.container_text else {
            return false;
        };
        let has_open_items = container_text.starts_with("pub enum")
            || container_text.starts_with("pub trait")
            || container_text.starts_with("declare_routines!");
        code_text.starts_with("pub ")
            || has_open_items && code_text.starts_with(char::is_alphanumeric)
    }

    fn take_item<'text>(
        &mut self,
        indent_width: usize,
        first_text: &str,
        source_lines: &mut impl Iterator<Item = &'text str>,
    ) {
        let mut item_text = first_text.to_string();
        // A list of names goes on past its bracket.
        let is_name_list = first_text.starts_with("pub use");
        while !(item_text.ends_with([';', '}'])
            || item_text.ends_with('{') && !is_name_list
            || indent_width > 0 && is_whole(&item_text))
        {
            let Some(next_line) = source_lines.next() else {
                break;
            };
            if !item_text.ends_with('(') {
                item_text.push(' ');
            }
            item_text.push_str(next_line.trim());
        }
        let is_opened = item_text.ends_with('{');
        let shown_text = item_text.trim_end_matches(['{', ',', ';', ' ']).to_string();
        let is_hidden = self.is_hidden || self.is_container_hidden;
        let is_impl = shown_text.starts_with("impl");
        // The `impl` of a type's own functions is only where they are.
        if !self.is_test_code
            && (!is_impl || shown_text.contains(" for "))
            && !shown_text.starts_with("declare_routines!")
        {
            let container_text = match &self.container_text {
                Some(container_text) if indent_width > 0 => format!("{container_text}: "),
                _ => String::new(),
            };
            self.found_items.push(format!(
                "{}{}: {container_text}{shown_text}",
                if is_hidden { "nphp's side, " } else { "" },
                self.source_name,
            ));
        }
        if indent_width == 0 && is_opened && !self.is_test_code {
            self.container_text = Some(shown_text);
            self.is_container_hidden = self.is_hidden;
        }
    }
}

/// Whether the text of a field, a variant or a function ends here.
fn is_whole(item_text: &str) -> bool {
    let count_letters = |letters: [char; 2]| item_text.matches(letters).count();
    item_text.ends_with(',') && count_letters(['(', '[']) == count_letters([')', ']'])
}

/// Everything the interface's sources offer, sorted by file and place.
fn read_interface() -> String {
    let source_folder = find_crate_folder().join("../nphp-extension/src");
    let mut source_names: Vec<String> = std::fs::read_dir(&source_folder)
        .expect("the interface's sources")
        .map(|folder_entry| {
            let entry_name = folder_entry.expect("a file").file_name();
            entry_name.into_string().expect("its name")
        })
        .collect();
    source_names.sort();
    let mut list_text = String::from(
        "# Everything the interface of extensions offers (dev-docs/10-extensions.md):\n\
         # each item another crate can name in crates/nphp-extension, and the\n\
         # routines nphp gives it. A test compares this list with the sources;\n\
         # after a change that is meant, write it again:\n\
         #\n\
         #   cargo test -p nphp --test extension_interface_test write_interface_list -- --ignored\n",
    );
    for source_name in source_names {
        let source_text = std::fs::read_to_string(source_folder.join(&source_name)).expect("text");
        // All of this file is nphp's own side.
        let is_engine_side = source_name == "engine_side.rs";
        for found_item in ItemReader::read_items(&source_name, &source_text) {
            if is_engine_side {
                list_text.push_str("nphp's side, ");
            }
            list_text.push_str(&found_item);
            list_text.push('\n');
        }
    }
    list_text
}

#[test]
fn keeps_interface_list() {
    let kept_text = std::fs::read_to_string(find_crate_folder().join(INTERFACE_LIST_NAME))
        .expect("the kept list");
    let interface_text = read_interface();
    let list_missing = |whole_text: &str, other_text: &str| -> Vec<String> {
        whole_text
            .lines()
            .filter(|whole_line| {
                !other_text
                    .lines()
                    .any(|other_line| other_line == *whole_line)
            })
            .map(str::to_string)
            .collect()
    };
    let (new_items, gone_items) = (
        list_missing(&interface_text, &kept_text),
        list_missing(&kept_text, &interface_text),
    );
    assert!(
        kept_text == interface_text,
        "the interface isn't what {INTERFACE_LIST_NAME} says.\nNew: {new_items:#?}\nGone: {gone_items:#?}"
    );
    // The reader sees what there is: these are of each kind it reads.
    for known_text in [
        "function_call.rs: impl<'call, RequestState: Default + 'static> FunctionCall<'call, RequestState>: pub fn read_text(",
        "function_call.rs: pub enum StopKind: ValueError",
        "item_descriptions.rs: pub struct FunctionDescription<RequestState: 'static>: pub calls_script: bool",
        "given_values.rs: impl From<bool> for GivenValue",
        "nphp's side, engine_side.rs: declare_routines!: nphp_host_create_text: fn(",
        "nphp's side, function_call.rs: pub fn create_raw(",
    ] {
        assert!(
            interface_text.contains(known_text),
            "{known_text}\n{interface_text}"
        );
    }
}

#[test]
#[ignore = "writes extension_interface.txt again, for a change that is meant"]
fn write_interface_list() {
    std::fs::write(
        find_crate_folder().join(INTERFACE_LIST_NAME),
        read_interface(),
    )
    .expect("the list is written");
}

/// Each line of the list of what an extension does outside the interface
/// names an extension, what the check says and the reason.
#[test]
fn explains_every_exception() {
    let list_path = find_crate_folder().join(extension_checks::EXCEPTION_LIST_NAME);
    let list_text = std::fs::read_to_string(list_path).expect("the list of exceptions");
    for list_line in list_text
        .lines()
        .filter(|list_line| !list_line.starts_with('#'))
    {
        let reason_text = list_line
            .split_once(": ")
            .and_then(|(_, rest_text)| rest_text.split_once(" -- "))
            .map_or("", |(_, reason_text)| reason_text.trim());
        assert!(!reason_text.is_empty(), "no reason: {list_line}");
    }
}

/// A copy of the test extension, changed, as nphp's build would check it.
struct ExtensionCopy {
    copy_folder: PathBuf,
}

impl Drop for ExtensionCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.copy_folder);
    }
}

impl ExtensionCopy {
    /// Copies `crates/extensions/test-probe`, with `old_text` replaced by
    /// `new_text` in its file `file_name`.
    fn create_copy(copy_name: &str, (file_name, old_text, new_text): (&str, &str, &str)) -> Self {
        let copy_folder =
            std::env::temp_dir().join(format!("nphp-extension-{}-{copy_name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&copy_folder);
        let source_folder = find_crate_folder().join("../extensions/test-probe");
        for copied_name in ["Cargo.toml", "src/lib.rs"] {
            let mut file_text =
                std::fs::read_to_string(source_folder.join(copied_name)).expect("its file");
            if copied_name == file_name {
                assert!(file_text.contains(old_text), "{copy_name}: {old_text}");
                file_text = file_text.replacen(old_text, new_text, 1);
            }
            let copied_path = copy_folder.join("test-probe").join(copied_name);
            std::fs::create_dir_all(copied_path.parent().expect("a folder")).expect("a folder");
            std::fs::write(copied_path, file_text).expect("the copy");
        }
        ExtensionCopy { copy_folder }
    }

    /// Builds the copy as nphp's build does, then checks it: what the
    /// check found, or what the compiler said when it doesn't build.
    fn check_copy(&self) -> Result<Vec<String>, String> {
        let interface_path = self.copy_folder.join("libnphp_extension.rlib");
        let interface_source = find_crate_folder().join("../nphp-extension/src/lib.rs");
        run_compiler(&mut library_builds::create_library_command(
            "nphp_extension",
            &interface_source,
            &interface_path,
            &[],
        ))
        .expect("the interface builds");
        let source_folder = self.copy_folder.join("test-probe");
        let library_path = self.copy_folder.join("libnphp_test_probe.rlib");
        run_compiler(&mut library_builds::create_library_command(
            "nphp_test_probe",
            &source_folder.join("src/lib.rs"),
            &library_path,
            &[("nphp_extension".to_string(), interface_path)],
        ))?;
        Ok(extension_checks::check_extension(
            "nphp_test_probe",
            &source_folder,
            &library_path,
            &library_path.with_extension("d"),
            &self.copy_folder,
        ))
    }
}

fn run_compiler(library_command: &mut Command) -> Result<(), String> {
    let compiler_output = library_command.output_within_limit().expect("rustc runs");
    if compiler_output.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&compiler_output.stderr).into_owned())
}

/// That the checks find `expected_texts` in the copy, each in a line.
fn check_found_lines(copy_name: &str, copy_change: (&str, &str, &str), expected_texts: &[&str]) {
    let found_lines = ExtensionCopy::create_copy(copy_name, copy_change)
        .check_copy()
        .unwrap_or_else(|error_text| panic!("{copy_name} builds:\n{error_text}"));
    for expected_text in expected_texts {
        assert!(
            found_lines
                .iter()
                .any(|found_line| found_line.contains(expected_text)),
            "{copy_name}: no line with {expected_text}: {found_lines:#?}"
        );
    }
    assert!(
        !expected_texts.is_empty() || found_lines.is_empty(),
        "{copy_name}: {found_lines:#?}"
    );
}

/// That the copy doesn't build, for this reason of the compiler's.
fn check_refused_build(copy_name: &str, copy_change: (&str, &str, &str), expected_text: &str) {
    let build_result = ExtensionCopy::create_copy(copy_name, copy_change).check_copy();
    let error_text = build_result.expect_err(copy_name);
    assert!(
        error_text.contains(expected_text),
        "{copy_name}:\n{error_text}"
    );
}

/// The start of what `probe_repeat` does, where a copy does more.
const BODY_START: &str = "    let times_count = function_call.read_integer(1);\n";

#[test]
fn accepts_unchanged_extension() {
    check_found_lines("unchanged", ("src/lib.rs", "", ""), &[]);
}

#[test]
fn finds_writable_place() {
    let counted_body = "    let times_count = function_call.read_integer(1);
    static CALL_COUNT: core::sync::atomic::AtomicI64 = core::sync::atomic::AtomicI64::new(0);
    let times_count = times_count + CALL_COUNT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);\n";
    check_found_lines(
        "writable",
        ("src/lib.rs", BODY_START, counted_body),
        &["it has a place to write to: .bss"],
    );
    let filled_body = counted_body.replace("::new(0)", "::new(7)");
    check_found_lines(
        "filled",
        ("src/lib.rs", BODY_START, &filled_body),
        &["it has a place to write to: .data"],
    );
}

/// Only unsafe code can call the system, and an extension has none: the
/// copy takes that line out, which is found too.
#[test]
fn finds_system_call() {
    let extension_path = find_crate_folder().join("../extensions/test-probe/src/lib.rs");
    let source_text = std::fs::read_to_string(extension_path).expect("its source");
    let calling_text = source_text.replace("#![forbid(unsafe_code)]\n", "").replace(
        BODY_START,
        "    let mut times_count = function_call.read_integer(1);
    // Safety: getpid only gives a number.
    unsafe { core::arch::asm!(\"syscall\", inout(\"rax\") 39_i64 => times_count, out(\"rcx\") _, out(\"r11\") _) };\n",
    );
    check_found_lines(
        "system",
        ("src/lib.rs", &source_text, &calling_text),
        &[
            "it calls the system: syscall",
            "its source has no line #![forbid(unsafe_code)]",
        ],
    );
}

#[test]
fn finds_outside_code() {
    // Another library, which nphp's build would give it if it were asked.
    check_found_lines(
        "manifest",
        (
            "Cargo.toml",
            "[dependencies]\n",
            "[dependencies]\nnphp = { path = \"../../nphp\" }\n",
        ),
        &["it depends on more than nphp-extension: nphp = "],
    );
    check_found_lines(
        "script",
        ("Cargo.toml", "publish = false\n", "build = \"build.rs\"\n"),
        &["it has a build script"],
    );
    // A file of nphp's, read as if it were its own.
    let layout_path = find_crate_folder().join("src/native_layout.rs");
    let outside_line = format!(
        "#[path = {layout_path:?}]\n#[allow(dead_code)]\nmod native_layout;\n\nuse nphp_extension::{{\n"
    );
    check_found_lines(
        "file",
        ("src/lib.rs", "use nphp_extension::{\n", &outside_line),
        &["src/native_layout.rs, which isn't its own"],
    );
    // Code only one mode has.
    check_found_lines(
        "mode",
        (
            "src/lib.rs",
            BODY_START,
            "    let times_count = function_call.read_integer(1) + cfg!(nphp_runtime) as i64;\n",
        ),
        &[": cfg"],
    );
    check_found_lines(
        "library",
        (
            "src/lib.rs",
            "use nphp_extension::{\n",
            "extern crate alloc;\nuse nphp_extension::{\n",
        ),
        &[": extern"],
    );
}

/// What isn't in the interface has no name in an extension.
#[test]
fn refuses_outside_names() {
    for (copy_name, new_body, expected_text) in [
        (
            "engine",
            "    let times_count = nphp::script_value::ScriptValue::NULL_VALUE;\n",
            "error[E0433]",
        ),
        (
            "standard",
            "    let times_count = std::env::args().count() as i64;\n",
            "error[E0433]",
        ),
        (
            "memory",
            "    let times_count = alloc::vec::Vec::<u8>::new().len() as i64;\n",
            "error[E0433]",
        ),
        (
            "routine",
            "    let times_count = unsafe { nphp_extension::engine_side::nphp_host_count_items(0) } as i64;\n",
            "usage of an `unsafe` block",
        ),
        (
            "fields",
            "    let times_count = function_call.argument_items.len() as i64;\n",
            "error[E0616]",
        ),
    ] {
        check_refused_build(
            copy_name,
            ("src/lib.rs", BODY_START, new_body),
            expected_text,
        );
    }
}

/// The tests' own extensions are in nphp only when tests ask for them: the
/// nphp of a normal build doesn't know them, and has nothing of theirs.
#[test]
fn has_no_test_extension() {
    if cfg!(feature = "test-extensions") {
        return;
    }
    let program_bytes = std::fs::read(env!("CARGO_BIN_EXE_nphp")).expect("nphp's file");
    for test_name in [
        "probe_repeat",
        "probe_history",
        "twin_pad",
        "PROBE_MOST_TIMES",
        "nphp_test_",
    ] {
        assert!(
            !program_bytes
                .windows(test_name.len())
                .any(|file_bytes| file_bytes == test_name.as_bytes()),
            "nphp has {test_name}"
        );
    }
    let script_path =
        std::env::temp_dir().join(format!("nphp-no-test-extension-{}.php", std::process::id()));
    std::fs::write(
        &script_path,
        "<?php echo extension_loaded('probe') ? 'has probe' : 'no probe', \
         function_exists('probe_repeat') ? 'has it' : ' no function';\nprobe_repeat('a');",
    )
    .expect("the script");
    let script_output = Command::new(env!("CARGO_BIN_EXE_nphp"))
        .arg(&script_path)
        .output_within_limit()
        .expect("nphp runs");
    let _ = std::fs::remove_file(&script_path);
    let output_text = String::from_utf8_lossy(&script_output.stdout).into_owned();
    assert!(
        output_text.starts_with("no probe no function")
            && output_text.contains("Call to undefined function probe_repeat()"),
        "{output_text}"
    );
}
