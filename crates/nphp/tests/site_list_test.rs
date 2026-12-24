//! What nphp lacks for the two reference sites (epic 34, story 2):
//! WordPress 7.1.5 and a Laravel 13 application with its packages. The
//! lists `nphp check` prints for them are kept in
//! `comparison/site_check/wordpress.txt` and `laravel.txt`; the test fails
//! when one is not what `nphp check` prints now. A pull request that
//! brings nphp something the sites use makes them shorter, and writes
//! them again:
//!
//! ```text
//! sh comparison/site_check/fetch_sites.sh
//! sh comparison/site_check/write_site_lists.sh
//! ```
//!
//! It needs the sites, so it runs only when asked (CI does this on every
//! pull request):
//!
//! ```text
//! cargo test --release --test site_list_test -- --ignored --nocapture
//! ```
//!
//! The sites' code is read, never run.

mod common;
use common::RunLimit;

use std::path::Path;
use std::process::Command;

/// How to write the lists again, for the failure's message.
const WRITE_COMMAND: &str =
    "sh comparison/site_check/fetch_sites.sh && sh comparison/site_check/write_site_lists.sh";

/// How many different lines a failure shows.
const SHOWN_LINE_COUNT: usize = 20;

#[test]
#[ignore = "needs the reference sites; run with --ignored"]
fn keeps_site_lists() {
    let repository_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut problem_text = String::new();
    for site_name in ["wordpress", "laravel"] {
        let site_folder = repository_root.join("target/sites").join(site_name);
        assert!(
            site_folder.is_dir(),
            "{} is missing: sh comparison/site_check/fetch_sites.sh",
            site_folder.display()
        );
        let check_output = Command::new(env!("CARGO_BIN_EXE_nphp"))
            .arg("check")
            .arg(&site_folder)
            .output_within_limit()
            .expect("nphp runs");
        assert!(
            matches!(check_output.status.code(), Some(0 | 1)),
            "nphp check failed on {site_name}: {}",
            String::from_utf8_lossy(&check_output.stderr)
        );
        let new_list = String::from_utf8(check_output.stdout).expect("the list is UTF-8");
        let list_path = format!("comparison/site_check/{site_name}.txt");
        let kept_list = std::fs::read_to_string(repository_root.join(&list_path))
            .unwrap_or_else(|read_error| panic!("{list_path}: {read_error}"));
        if new_list == kept_list {
            println!("{list_path} is what nphp check prints");
            continue;
        }
        problem_text.push_str(&format!(
            "\n{list_path} is not what nphp check prints now:\n"
        ));
        let line_changes = list_line_changes(&kept_list, &new_list);
        for line_change in line_changes.iter().take(SHOWN_LINE_COUNT) {
            problem_text.push_str(&format!("{line_change}\n"));
        }
        if line_changes.len() > SHOWN_LINE_COUNT {
            problem_text.push_str(&format!(
                "and {} lines more\n",
                line_changes.len() - SHOWN_LINE_COUNT
            ));
        }
    }
    assert!(
        problem_text.is_empty(),
        "{problem_text}\nWhen the change is meant, write the lists again and commit them:\n\n    {WRITE_COMMAND}\n"
    );
}

/// The lines that are only in the kept list (`-`) or only in the new one
/// (`+`).
fn list_line_changes(kept_list: &str, new_list: &str) -> Vec<String> {
    let list_others = |list_text: &str, other_text: &str, change_mark: char| {
        let other_lines: std::collections::HashSet<&str> = other_text.lines().collect();
        list_text
            .lines()
            .filter(|list_line| !other_lines.contains(list_line))
            .map(|list_line| format!("{change_mark} {list_line}"))
            .collect::<Vec<_>>()
    };
    let mut line_changes = list_others(kept_list, new_list, '-');
    line_changes.extend(list_others(new_list, kept_list, '+'));
    line_changes
}
