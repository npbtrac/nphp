//! The tokens `nphp check` reads (`src/site_lexer.rs`) against those of
//! PHP 8.5.13's own tokenizer, `token_get_all()`: on every file of
//! php-src's tests, whole (their text outside `<?php` included), and on
//! every PHP file of the two reference sites (epic 34, story 2). The
//! names and lengths of a file's tokens must be PHP's, one by one. The
//! second half compares which files PHP's parser takes with which
//! `nphp check` can read.
//!
//! It needs PHP, the tests and the sites, so it runs only when asked, in
//! the comparison image (CI does this on every pull request) or on any
//! machine with PHP 8.5.13 (`PHP_BINARY` names another than the `php` in
//! PATH):
//!
//! ```text
//! sh comparison/php_tests/fetch_php_tests.sh
//! sh comparison/site_check/fetch_sites.sh
//! cargo test --release --test site_token_test -- --ignored --nocapture
//! ```

// The parser's own part of it isn't needed here.
#[allow(dead_code)]
#[path = "../src/site_lexer.rs"]
mod site_lexer;

mod common;
use common::RunLimit;

use site_lexer::{SiteScanner, TokenKind};
use std::path::{Path, PathBuf};
use std::process::Command;

const TEST_FOLDER: &str = "target/php-tests/php-8.5.13";
const SITE_FOLDER: &str = "target/sites";

/// The files of a folder and those below it that `is_wanted` takes, in
/// the order of their paths.
fn list_folder_files(folder_path: &Path, is_wanted: fn(&str) -> bool) -> Vec<PathBuf> {
    let mut file_items = Vec::new();
    let mut folder_items = vec![folder_path.to_path_buf()];
    while let Some(folder_path) = folder_items.pop() {
        let folder_entries = std::fs::read_dir(&folder_path).unwrap_or_else(|read_error| {
            panic!(
                "{}: {read_error}: fetch it first (see the top of this file)",
                folder_path.display()
            )
        });
        for folder_entry in folder_entries {
            let folder_entry = folder_entry.expect("a folder's entry");
            let entry_type = folder_entry.file_type().expect("an entry's type");
            let entry_path = folder_entry.path();
            if entry_type.is_dir() {
                folder_items.push(entry_path);
            } else if entry_type.is_file() && entry_path.to_str().is_some_and(is_wanted) {
                file_items.push(entry_path);
            }
        }
    }
    file_items.sort();
    file_items
}

fn find_repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A folder of this test's own, empty.
fn create_test_folder(folder_name: &str) -> PathBuf {
    let folder_path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(folder_name);
    let _ = std::fs::remove_dir_all(&folder_path);
    std::fs::create_dir_all(&folder_path).expect("a folder for the test");
    folder_path
}

/// The tokens of a file as `list_tokens.php` prints them, a line each. As
/// `token_get_all()`, everything after `__halt_compiler();` is one.
fn list_token_lines(code_bytes: &[u8]) -> Vec<String> {
    let mut token_lines = Vec::new();
    let mut site_scanner = SiteScanner::create_scanner(code_bytes);
    let mut tokens_to_halt = None;
    while let Some(site_token) = site_scanner.scan_token() {
        let token_length = site_token.end_offset - site_token.start_offset;
        let token_name = match site_token.token_kind {
            TokenKind::OwnCharacter(_) => {
                String::from_utf8_lossy(&code_bytes[site_token.start_offset..site_token.end_offset])
                    .into_owned()
            }
            token_kind => token_kind.find_php_name().unwrap_or_default().to_string(),
        };
        token_lines.push(format!("{token_name} {token_length}\n"));
        let is_ignorable = matches!(
            site_token.token_kind,
            TokenKind::WhiteSpace
                | TokenKind::OpenTag
                | TokenKind::CommentText
                | TokenKind::DocComment
        );
        match tokens_to_halt {
            None if site_token.token_kind == TokenKind::HaltCompiler => tokens_to_halt = Some(3),
            Some(1) if !is_ignorable => {
                let rest_length = code_bytes.len() - site_token.end_offset;
                if rest_length > 0 {
                    token_lines.push(format!("T_INLINE_HTML {rest_length}\n"));
                }
                break;
            }
            Some(token_count) if !is_ignorable => tokens_to_halt = Some(token_count - 1),
            _ => {}
        }
    }
    token_lines
}

/// FNV-1a, 64 bits, as PHP's `hash('fnv1a64', ...)`.
fn count_text_hash(token_lines: &[String]) -> u64 {
    token_lines
        .iter()
        .flat_map(|token_line| token_line.bytes())
        .fold(0xcbf2_9ce4_8422_2325, |hash_value, text_byte| {
            (hash_value ^ u64::from(text_byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// What `list_tokens.php` prints for the files.
fn ask_php_tokens(file_items: &[PathBuf], test_folder: &Path, shows_all: bool) -> String {
    let list_path = test_folder.join("file_list.txt");
    let list_text: String = file_items
        .iter()
        .map(|file_path| format!("{}\n", file_path.display()))
        .collect();
    std::fs::write(&list_path, list_text).expect("the list of files");
    let php_binary = std::env::var("PHP_BINARY").unwrap_or_else(|_| "php".to_string());
    let php_output = Command::new(&php_binary)
        .arg("-n")
        .arg(find_repository_root().join("comparison/site_check/list_tokens.php"))
        .arg(&list_path)
        .args(shows_all.then_some("all"))
        .output_within_limit()
        .unwrap_or_else(|run_error| panic!("{php_binary}: {run_error}"));
    assert!(php_output.status.success(), "{php_binary} failed");
    String::from_utf8_lossy(&php_output.stdout).into_owned()
}

#[test]
#[ignore = "needs PHP 8.5.13, php-src's tests and the reference sites; run with --ignored"]
fn splits_files_as_php_does() {
    let test_folder = create_test_folder("site_token_test");
    for (folder_name, is_wanted) in [
        (TEST_FOLDER, (|_| true) as fn(&str) -> bool),
        (SITE_FOLDER, |file_path| file_path.ends_with(".php")),
    ] {
        let file_items = list_folder_files(&find_repository_root().join(folder_name), is_wanted);
        let php_text = ask_php_tokens(&file_items, &test_folder, false);
        assert_eq!(php_text.lines().count(), file_items.len());
        let mut token_total = 0;
        let mut problem_items = Vec::new();
        for (file_path, php_line) in file_items.iter().zip(php_text.lines()) {
            let code_bytes = std::fs::read(file_path).expect("a file to split");
            let token_lines = list_token_lines(&code_bytes);
            token_total += token_lines.len();
            let own_line = format!(
                "{} {:016x}",
                token_lines.len(),
                count_text_hash(&token_lines)
            );
            if php_line.starts_with(&own_line) {
                continue;
            }
            let php_tokens = ask_php_tokens(std::slice::from_ref(file_path), &test_folder, true);
            let own_tokens = token_lines.concat();
            let same_count = php_tokens
                .lines()
                .zip(own_tokens.lines())
                .take_while(|(php_token, own_token)| php_token == own_token)
                .count();
            problem_items.push(format!(
                "{}: token {same_count} is {:?} in PHP, {:?} here",
                file_path.display(),
                php_tokens.lines().nth(same_count),
                own_tokens.lines().nth(same_count),
            ));
            if problem_items.len() >= 20 {
                break;
            }
        }
        assert!(
            problem_items.is_empty(),
            "the tokens are not PHP's:\n{}",
            problem_items.join("\n")
        );
        println!(
            "{folder_name}: {token_total} tokens of {} files, as in PHP",
            file_items.len()
        );
    }
}

/// Tests of php-src that PHP's parser takes, or refuses, and
/// `nphp check` doesn't, with the reason.
const OTHER_ANSWER_TESTS: [&str; 4] = [
    // Mistakes that hide no name, so the file is read on: `list()` with
    // no `=`, `(void)` before the last condition of a `for`, `static` as
    // a property's type.
    "Zend/tests/list/list_011.phpt",
    "Zend/tests/type_coercion/type_casts/gh18301_cast_to_void_statement_for_condition.phpt",
    "Zend/tests/type_declarations/relative_types/static/static_type_property.phpt",
    // Deeper than the levels `nphp check` reads, which it says.
    "Zend/tests/stack_limit/stack_limit_013.phpt",
];

/// `nphp check` can read what PHP's parser takes, and names what it
/// refuses: the same files, whatever is wrong with them.
#[test]
#[ignore = "needs PHP 8.5.13 and php-src's tests; run with --ignored"]
fn refuses_files_as_php_does() {
    let test_folder = create_test_folder("site_parser_test");
    let site_folder = test_folder.join("site");
    std::fs::create_dir_all(&site_folder).expect("a folder for the files");
    let file_items = list_folder_files(&find_repository_root().join(TEST_FOLDER), |_| true);
    let php_text = ask_php_tokens(&file_items, &test_folder, false);
    for (file_index, file_path) in file_items.iter().enumerate() {
        std::fs::copy(file_path, site_folder.join(format!("{file_index}.php")))
            .expect("a copy of the file");
    }
    let check_output = Command::new(env!("CARGO_BIN_EXE_nphp"))
        .args(["check", "--format", "json"])
        .arg(&site_folder)
        .output_within_limit()
        .expect("nphp runs");
    let json_text = String::from_utf8(check_output.stdout).expect("the list is UTF-8");
    let (_, unread_text) = json_text
        .split_once("\"not_read\": [")
        .expect("the files not read");
    let unread_map: std::collections::HashMap<usize, &str> = unread_text
        .lines()
        .filter_map(|unread_line| {
            let file_text = unread_line.trim_start().strip_prefix("{\"file\": \"")?;
            let (file_index, _) = file_text.split_once(".php\"")?;
            Some((file_index.parse().ok()?, unread_line))
        })
        .collect();
    let mut answer_counts = [0; 2];
    let mut problem_items = Vec::new();
    for (file_index, (file_path, php_line)) in file_items.iter().zip(php_text.lines()).enumerate() {
        // 2: refused by a rule beside the grammar, which `nphp check`
        // doesn't have.
        let is_taken = match php_line.rsplit(' ').next() {
            Some("1") => true,
            Some("0") => false,
            _ => continue,
        };
        answer_counts[usize::from(is_taken)] += 1;
        let unread_line = unread_map.get(&file_index);
        if unread_line.is_none() != is_taken
            && !OTHER_ANSWER_TESTS
                .iter()
                .any(|test_name| file_path.ends_with(test_name))
        {
            problem_items.push(format!(
                "{}: PHP {} it, nphp check: {}",
                file_path.display(),
                if is_taken { "takes" } else { "refuses" },
                unread_line.unwrap_or(&"takes it")
            ));
        }
    }
    assert!(
        problem_items.is_empty(),
        "{} files with another answer than PHP's:\n{}",
        problem_items.len(),
        problem_items.join("\n")
    );
    let [refused_count, taken_count] = answer_counts;
    println!(
        "{taken_count} files taken and {refused_count} refused, as in PHP but for {} listed",
        OTHER_ANSWER_TESTS.len()
    );
}
