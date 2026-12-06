//! The bundle format: a round trip, byte-identical output, refused
//! versions and settings, and damaged bundles that must give an error,
//! never a panic.

use nphp_bundle::{
    BUNDLE_FORMAT_VERSION, BundleBuilder, BundleSetting, EntryKind, check_relative_path,
    open_bundle,
};
use nphp_compiler::bytecode::CompiledScript;
use sha2::{Digest, Sha256};

fn compile_test_script(source_text: &str) -> CompiledScript {
    let parse_result = nphp_syntax::parse_source(source_text.as_bytes());
    assert!(
        parse_result.error_items.is_empty(),
        "the test script parses"
    );
    nphp_compiler::compile_script(
        &parse_result.source_file,
        source_text.as_bytes(),
        "/compiled/here.php",
    )
    .expect("the test script compiles")
}

fn create_test_setting() -> BundleSetting {
    BundleSetting::create_current("8.5")
}

/// A bundle of two PHP files and one other file, added in `path_order`.
fn build_test_bundle(path_order: &[&str]) -> Vec<u8> {
    let mut bundle_builder = BundleBuilder::new(create_test_setting());
    for relative_path in path_order {
        match *relative_path {
            "index.php" => {
                let source_text = "<?php echo __FILE__, ' ', 1 + 2, \"\\n\";";
                bundle_builder
                    .add_script_entry(
                        b"index.php",
                        source_text.as_bytes().to_vec(),
                        &compile_test_script(source_text),
                    )
                    .expect("index.php is added");
            }
            "lib/helper.php" => {
                let source_text = "<?php function help_me() { return __DIR__; }";
                bundle_builder
                    .add_script_entry(
                        b"lib/helper.php",
                        source_text.as_bytes().to_vec(),
                        &compile_test_script(source_text),
                    )
                    .expect("lib/helper.php is added");
            }
            "css/site.css" => bundle_builder
                .add_data_entry(b"css/site.css", b"body { color: red }".to_vec())
                .expect("css/site.css is added"),
            other_path => panic!("unknown test path {other_path}"),
        }
    }
    bundle_builder.write_bundle_bytes()
}

/// Replaces the content hash at the end, so a test can change bytes and
/// still get past the hash check.
fn rewrite_content_hash(bundle_bytes: &mut [u8]) {
    let content_end = bundle_bytes.len() - 32;
    let content_hash = Sha256::digest(&bundle_bytes[..content_end]);
    bundle_bytes[content_end..].copy_from_slice(&content_hash);
}

#[test]
fn test_bundle_round_trip() {
    let bundle_bytes = build_test_bundle(&["index.php", "lib/helper.php", "css/site.css"]);
    let bundle_view = open_bundle(&bundle_bytes).expect("the bundle opens");
    assert_eq!(bundle_view.count_entries(), 3);
    assert_eq!(*bundle_view.get_setting(), create_test_setting());
    let path_items: Vec<&[u8]> = bundle_view
        .list_entries()
        .map(|bundle_entry| bundle_entry.relative_path)
        .collect();
    assert_eq!(
        path_items,
        vec![&b"css/site.css"[..], b"index.php", b"lib/helper.php"]
    );

    let index_entry = bundle_view
        .find_entry(b"index.php")
        .expect("index.php is found");
    assert_eq!(index_entry.entry_kind, EntryKind::ScriptFile);
    assert_eq!(
        index_entry.source_bytes,
        b"<?php echo __FILE__, ' ', 1 + 2, \"\\n\";"
    );
    let loaded_script = index_entry
        .load_compiled_script(&create_test_setting().create_unit_setting())
        .expect("the unit loads");
    assert_eq!(
        loaded_script,
        compile_test_script("<?php echo __FILE__, ' ', 1 + 2, \"\\n\";")
    );

    let css_entry = bundle_view
        .find_entry(b"css/site.css")
        .expect("the css is found");
    assert_eq!(css_entry.entry_kind, EntryKind::DataFile);
    assert_eq!(css_entry.source_bytes, b"body { color: red }");
    assert!(css_entry.unit_bytes.is_empty());
    assert!(
        css_entry
            .load_compiled_script(&create_test_setting().create_unit_setting())
            .is_err()
    );

    assert!(bundle_view.find_entry(b"missing.php").is_none());
    assert!(bundle_view.find_entry(b"lib").is_none());
    assert_eq!(bundle_view.format_content_hash().len(), 64);
}

#[test]
fn test_same_input_gives_byte_identical_bundle() {
    let first_bytes = build_test_bundle(&["index.php", "lib/helper.php", "css/site.css"]);
    let second_bytes = build_test_bundle(&["css/site.css", "lib/helper.php", "index.php"]);
    assert_eq!(first_bytes, second_bytes);
    let other_bytes = build_test_bundle(&["index.php", "css/site.css"]);
    assert_ne!(first_bytes, other_bytes);
}

#[test]
fn test_empty_bundle_opens() {
    let bundle_bytes = BundleBuilder::new(create_test_setting()).write_bundle_bytes();
    let bundle_view = open_bundle(&bundle_bytes).expect("an empty bundle opens");
    assert_eq!(bundle_view.count_entries(), 0);
    assert!(bundle_view.find_entry(b"index.php").is_none());
}

#[test]
fn test_other_nphp_version_is_refused() {
    let mut old_setting = create_test_setting();
    old_setting.nphp_version = "0.0.1".to_string();
    let bundle_bytes = BundleBuilder::new(old_setting).write_bundle_bytes();
    let bundle_view = open_bundle(&bundle_bytes).expect("the bundle itself is valid");
    let setting_error = bundle_view
        .check_setting(&create_test_setting())
        .expect_err("another nphp version is refused");
    assert!(
        setting_error.error_message.contains("nphp 0.0.1")
            && setting_error.error_message.contains("compile it again"),
        "{setting_error}"
    );
}

#[test]
fn test_other_compile_setting_is_refused() {
    let mut other_setting = create_test_setting();
    other_setting.compile_setting_items = vec![("short_open_tag".to_string(), "0".to_string())];
    let bundle_bytes = BundleBuilder::new(other_setting.clone()).write_bundle_bytes();
    let bundle_view = open_bundle(&bundle_bytes).expect("the bundle itself is valid");
    let setting_error = bundle_view
        .check_setting(&create_test_setting())
        .expect_err("another short_open_tag is refused");
    assert!(
        setting_error
            .error_message
            .contains("short_open_tag=0, not short_open_tag=1"),
        "{setting_error}"
    );

    other_setting
        .compile_setting_items
        .push(("zend.multibyte".to_string(), "1".to_string()));
    other_setting.compile_setting_items[0].1 = "1".to_string();
    assert_eq!(
        create_test_setting().describe_difference(&other_setting),
        Some("zend.multibyte=1, which is not set here".to_string())
    );

    let mut other_format = create_test_setting();
    other_format.unit_format_version += 1;
    assert!(
        create_test_setting()
            .describe_difference(&other_format)
            .is_some_and(|difference_text| difference_text.starts_with("bytecode format"))
    );
}

#[test]
fn test_other_bundle_format_is_refused() {
    let mut bundle_bytes = build_test_bundle(&["index.php"]);
    bundle_bytes[8..12].copy_from_slice(&(BUNDLE_FORMAT_VERSION + 1).to_le_bytes());
    rewrite_content_hash(&mut bundle_bytes);
    let format_error = open_bundle(&bundle_bytes).expect_err("another format is refused");
    assert!(
        format_error.error_message.contains("compile it again"),
        "{format_error}"
    );
}

#[test]
fn test_unit_of_other_nphp_is_refused() {
    let bundle_bytes = build_test_bundle(&["index.php"]);
    let bundle_view = open_bundle(&bundle_bytes).expect("the bundle opens");
    let mut other_setting = create_test_setting().create_unit_setting();
    other_setting.nphp_version = "9.9.9".to_string();
    let index_entry = bundle_view
        .find_entry(b"index.php")
        .expect("index.php is found");
    assert!(index_entry.load_compiled_script(&other_setting).is_err());
}

#[test]
fn test_invalid_paths_are_refused() {
    for bad_path in [
        &b""[..],
        b"/etc/passwd",
        b"../outside.php",
        b"a/../b.php",
        b"a//b.php",
        b"./a.php",
        b"a/",
        b"nul\0.php",
    ] {
        assert!(check_relative_path(bad_path).is_err(), "{bad_path:?}");
        let mut bundle_builder = BundleBuilder::new(create_test_setting());
        assert!(bundle_builder.add_data_entry(bad_path, Vec::new()).is_err());
    }
    assert!(check_relative_path(b"wp-includes/version.php").is_ok());
    assert!(check_relative_path(b".htaccess").is_ok());
    assert!(check_relative_path(b"a/..b/c").is_ok());

    let mut bundle_builder = BundleBuilder::new(create_test_setting());
    bundle_builder
        .add_data_entry(b"a.txt", Vec::new())
        .expect("a.txt is added");
    assert!(bundle_builder.add_data_entry(b"a.txt", Vec::new()).is_err());
}

#[test]
fn test_truncated_bundle_gives_an_error() {
    let bundle_bytes = build_test_bundle(&["index.php", "lib/helper.php", "css/site.css"]);
    for kept_length in 0..bundle_bytes.len() {
        assert!(
            open_bundle(&bundle_bytes[..kept_length]).is_err(),
            "a bundle cut to {kept_length} bytes opens"
        );
    }
}

#[test]
fn test_changed_byte_gives_an_error() {
    let bundle_bytes = build_test_bundle(&["index.php", "lib/helper.php", "css/site.css"]);
    for byte_index in 0..bundle_bytes.len() {
        let mut changed_bytes = bundle_bytes.clone();
        changed_bytes[byte_index] ^= 0x41;
        assert!(
            open_bundle(&changed_bytes).is_err(),
            "a bundle with byte {byte_index} changed opens"
        );
    }
}

/// Hand-edited bundles whose content hash was made to match: every field
/// of the preamble and the entry table set to awkward values. Each must
/// open with an error or open and read back without a panic.
#[test]
fn test_hand_edited_bundle_never_panics() {
    let bundle_bytes = build_test_bundle(&["index.php", "lib/helper.php", "css/site.css"]);
    let unit_setting = create_test_setting().create_unit_setting();
    let table_offset = u64::from_le_bytes(bundle_bytes[32..40].try_into().unwrap()) as usize;
    let table_end = table_offset + 3 * 56;
    let mut field_offset_items: Vec<usize> = (8..48).step_by(4).collect();
    field_offset_items.extend((table_offset..table_end).step_by(8));
    let awkward_value_items: [u64; 9] = [
        0,
        1,
        7,
        47,
        48,
        u32::MAX as u64,
        u64::MAX,
        u64::MAX - 7,
        bundle_bytes.len() as u64,
    ];
    let mut opened_count = 0;
    for field_offset in field_offset_items {
        for awkward_value in awkward_value_items {
            let mut changed_bytes = bundle_bytes.clone();
            let field_size = if field_offset < 16 { 4 } else { 8 };
            changed_bytes[field_offset..field_offset + field_size]
                .copy_from_slice(&awkward_value.to_le_bytes()[..field_size]);
            rewrite_content_hash(&mut changed_bytes);
            if let Ok(bundle_view) = open_bundle(&changed_bytes) {
                opened_count += 1;
                for bundle_entry in bundle_view.list_entries() {
                    let _ = bundle_view.find_entry(bundle_entry.relative_path);
                    let _ = bundle_entry.load_compiled_script(&unit_setting);
                }
            }
        }
    }
    // Some edits leave a valid bundle (a length changed to what it was).
    assert!(opened_count > 0);
}

/// Random changes to a valid bundle, with the hash made to match, in a
/// fixed sequence: opening and reading must never panic.
#[test]
fn test_random_edits_never_panic() {
    let bundle_bytes = build_test_bundle(&["index.php", "lib/helper.php", "css/site.css"]);
    let unit_setting = create_test_setting().create_unit_setting();
    let iteration_count: u64 = std::env::var("NPHP_FUZZ_ITERATIONS")
        .ok()
        .and_then(|count_text| count_text.parse().ok())
        .unwrap_or(2000);
    let mut random_state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next_random = move || {
        random_state ^= random_state << 13;
        random_state ^= random_state >> 7;
        random_state ^= random_state << 17;
        random_state
    };
    for _ in 0..iteration_count {
        let mut changed_bytes = bundle_bytes.clone();
        for _ in 0..1 + next_random() % 4 {
            let byte_index = (next_random() as usize) % (changed_bytes.len() - 32);
            changed_bytes[byte_index] = next_random() as u8;
        }
        rewrite_content_hash(&mut changed_bytes);
        if let Ok(bundle_view) = open_bundle(&changed_bytes) {
            for bundle_entry in bundle_view.list_entries() {
                let _ = bundle_entry.load_compiled_script(&unit_setting);
            }
        }
    }
}
