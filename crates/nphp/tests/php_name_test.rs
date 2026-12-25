//! The names `nphp check` knows (`src/php_name_catalogue.txt`, which
//! `write_php_names.py` writes from php-src) against those PHP 8.5.13
//! gives by reflection, for the extensions that PHP has: every name of
//! PHP's is in the catalogue, below the same extension, and the catalogue
//! has no others but those listed here, with the reason.
//!
//! It needs PHP, so it runs only when asked, in the comparison image (CI
//! does this on every pull request) or on any machine with PHP 8.5.13
//! (`PHP_BINARY` names another than the `php` in PATH):
//!
//! ```text
//! cargo test --test php_name_test -- --ignored --nocapture
//! ```

mod common;
use common::RunLimit;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// Names php-src has and PHP on Linux doesn't show: of Windows, of other
/// systems, or of a build with other options. A site may name them, so
/// they stay in the catalogue.
const OTHER_BUILD_NAMES: [&str; 27] = [
    "LIBXML_NO_XXE",
    "OPENSSL_ALGO_MD2",
    "OPENSSL_SSLV23_PADDING",
    "POSIX_RLIMIT_KQUEUES",
    "POSIX_RLIMIT_NPTS",
    "ZEND_VERIFY_TYPE_INFERENCE",
    "config_get_hash",
    "opcache.cache_id",
    "opcache.file_cache_fallback",
    "opcache.mmap_base",
    "openssl_password_hash",
    "openssl_password_verify",
    "sapi_windows_cp_conv",
    "sapi_windows_cp_get",
    "sapi_windows_cp_is_utf8",
    "sapi_windows_cp_set",
    "sapi_windows_generate_ctrl_event",
    "sapi_windows_set_ctrl_handler",
    "sapi_windows_vt100_support",
    "session.encode_sources",
    "windows.show_crt_warning",
    "zend_thread_id",
    // The prefix of the constants of Windows' version.
    "PHP_WINDOWS_",
    // Reflection gives them to `standard`: they come with the program.
    "cli_get_process_title",
    "cli_set_process_title",
    // An alias, which reflection writes in lower case.
    "Dom\\DOMException",
    "dom\\domexception",
];

fn is_other_build_name(php_name: &str) -> bool {
    OTHER_BUILD_NAMES.contains(&php_name) || php_name.starts_with("PHP_WINDOWS_")
}

#[test]
#[ignore = "needs PHP 8.5.13; run with --ignored"]
fn has_every_php_name() {
    let crate_folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    let php_binary = std::env::var("PHP_BINARY").unwrap_or_else(|_| "php".to_string());
    let php_output = Command::new(&php_binary)
        .arg("-n")
        .arg(crate_folder.join("../../comparison/site_check/list_php_names.php"))
        .output_within_limit()
        .unwrap_or_else(|run_error| panic!("{php_binary}: {run_error}"));
    assert!(php_output.status.success(), "{php_binary} failed");
    // The extension of each kind and name.
    let mut php_names = BTreeMap::new();
    for name_line in String::from_utf8_lossy(&php_output.stdout).lines() {
        let mut line_parts = name_line.splitn(3, '\t').map(str::to_string);
        let (Some(extension_name), Some(kind_name), Some(php_name)) =
            (line_parts.next(), line_parts.next(), line_parts.next())
        else {
            panic!("not a name: {name_line:?}");
        };
        php_names.insert((kind_name, php_name), extension_name);
    }
    assert!(php_names.len() > 3000, "{} names", php_names.len());
    let php_extensions: std::collections::HashSet<&String> = php_names.values().collect();

    let catalogue_text = std::fs::read_to_string(crate_folder.join("src/php_name_catalogue.txt"))
        .expect("the catalogue");
    let mut catalogue_names = BTreeMap::new();
    let mut heading_parts = (String::new(), String::new());
    for catalogue_line in catalogue_text.lines() {
        if catalogue_line.starts_with('#') {
            continue;
        }
        if let Some((extension_name, kind_name)) = catalogue_line
            .strip_prefix('[')
            .and_then(|heading_text| heading_text.strip_suffix(']'))
            .and_then(|heading_text| heading_text.split_once(": "))
        {
            heading_parts = (extension_name.to_string(), kind_name.to_string());
            continue;
        }
        catalogue_names.insert(
            (heading_parts.1.clone(), catalogue_line.to_string()),
            heading_parts.0.clone(),
        );
    }

    let mut problem_items = Vec::new();
    for (name_key, extension_name) in &php_names {
        let catalogue_extension = catalogue_names.get(name_key);
        if catalogue_extension != Some(extension_name) && !is_other_build_name(&name_key.1) {
            problem_items.push(format!(
                "{name_key:?} is in {extension_name} in PHP, {catalogue_extension:?} here"
            ));
        }
    }
    for (name_key, extension_name) in &catalogue_names {
        if php_extensions.contains(extension_name)
            && !php_names.contains_key(name_key)
            && !is_other_build_name(&name_key.1)
        {
            problem_items.push(format!("{name_key:?} of {extension_name} is not in PHP"));
        }
    }
    assert!(
        problem_items.is_empty(),
        "write the catalogue again (python3 -I crates/nphp/write_php_names.py), or see why:\n{}",
        problem_items.join("\n")
    );
    println!(
        "{} names of {} extensions, as in PHP",
        php_names.len(),
        php_extensions.len()
    );
}
