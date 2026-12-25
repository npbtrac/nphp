//! The check of the list of what can block compiler mode (epic 15, #107,
//! story 1): every function and every class of PHP 8.5.13's core is
//! marked "blocks" or "does-not-block" in
//! `dev-docs/04-compiler-blocker-marks.txt`, and every marked name exists.
//! PHP itself lists its core's functions and classes.
//!
//! It needs PHP, so it runs only when asked, in the comparison image (CI
//! does this on every pull request) or on any machine with PHP 8.5:
//!
//! ```text
//! cargo test --test blocker_marks_test -- --ignored --nocapture
//! ```
//!
//! `PHP_BINARY` names another PHP than the `php` in PATH. The checking
//! itself is tested without PHP, with made-up lists.

mod common;
use common::RunLimit;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// The extensions of PHP 8.5.13's core: the part that can't be switched
/// off.
const CORE_EXTENSION_ITEMS: &[&str] = &[
    "Core",
    "standard",
    "SPL",
    "Reflection",
    "pcre",
    "date",
    "json",
    "hash",
    "random",
    "uri",
    "Zend OPcache",
];

/// The groups of `dev-docs/04-compiler-blockers.md`.
const GROUP_COUNT: u32 = 8;

/// A name PHP has, or one the marks file marks: `function strlen` or
/// `class Closure`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct MarkedName {
    name_kind: String,
    /// In lower case: PHP's function and class names ignore case.
    lower_name: String,
}

/// What a name is marked: the groups it blocks in (none: it doesn't
/// block).
#[derive(Debug, Clone, PartialEq, Eq)]
struct NameMark {
    written_name: String,
    blocking_group_items: Vec<u32>,
}

/// The marks file's lines, by name; an error names the first wrong line.
fn parse_mark_lines(marks_text: &str) -> Result<BTreeMap<MarkedName, NameMark>, String> {
    let mut mark_map = BTreeMap::new();
    for (line_index, mark_line) in marks_text.lines().enumerate() {
        let line_number = line_index + 1;
        if mark_line.trim().is_empty() || mark_line.starts_with('#') {
            continue;
        }
        let word_items: Vec<&str> = mark_line.split(' ').collect();
        let [name_kind, written_name, mark_word, group_words @ ..] = word_items.as_slice() else {
            return Err(format!("line {line_number}: not \"kind name mark\""));
        };
        if !matches!(*name_kind, "function" | "class") {
            return Err(format!(
                "line {line_number}: the kind {name_kind:?} is not function or class"
            ));
        }
        let blocking_group_items = match (*mark_word, group_words) {
            ("does-not-block", []) => Vec::new(),
            ("blocks", [_, ..]) => {
                let mut group_items = Vec::new();
                for group_word in group_words {
                    match group_word.parse::<u32>() {
                        Ok(group_number) if (1..=GROUP_COUNT).contains(&group_number) => {
                            group_items.push(group_number);
                        }
                        _ => {
                            return Err(format!(
                                "line {line_number}: {group_word:?} is not a group from 1 to {GROUP_COUNT}"
                            ));
                        }
                    }
                }
                group_items
            }
            _ => {
                return Err(format!(
                    "line {line_number}: the mark is not \"blocks <groups>\" or \"does-not-block\""
                ));
            }
        };
        let marked_name = MarkedName {
            name_kind: name_kind.to_string(),
            lower_name: written_name.to_ascii_lowercase(),
        };
        let name_mark = NameMark {
            written_name: written_name.to_string(),
            blocking_group_items,
        };
        if mark_map.insert(marked_name, name_mark).is_some() {
            return Err(format!(
                "line {line_number}: {name_kind} {written_name} is marked twice"
            ));
        }
    }
    Ok(mark_map)
}

/// What PHP printed (`function name` and `class Name` lines), as names.
fn parse_listed_names(listed_text: &str) -> Vec<MarkedName> {
    listed_text
        .lines()
        .filter_map(|listed_line| listed_line.split_once(' '))
        .map(|(name_kind, written_name)| MarkedName {
            name_kind: name_kind.to_string(),
            lower_name: written_name.to_ascii_lowercase(),
        })
        .collect()
}

/// The problems of the marks against PHP's names: a name with no mark, a
/// mark for a name PHP doesn't have. Empty when they agree.
fn compare_marks(
    mark_map: &BTreeMap<MarkedName, NameMark>,
    listed_names: &[MarkedName],
) -> Vec<String> {
    let mut problem_items = Vec::new();
    for listed_name in listed_names {
        if !mark_map.contains_key(listed_name) {
            problem_items.push(format!(
                "{} {} has no mark",
                listed_name.name_kind, listed_name.lower_name
            ));
        }
    }
    for (marked_name, name_mark) in mark_map {
        if !listed_names.contains(marked_name) {
            problem_items.push(format!(
                "{} {} is marked, and PHP's core has no such {}",
                marked_name.name_kind, name_mark.written_name, marked_name.name_kind
            ));
        }
    }
    problem_items
}

/// The functions and classes of PHP's core, as `php -n` lists them.
fn list_core_names() -> String {
    let php_binary = std::env::var("PHP_BINARY").unwrap_or_else(|_| "php".to_string());
    let extension_list = CORE_EXTENSION_ITEMS
        .iter()
        .map(|extension_name| format!("'{extension_name}'"))
        .collect::<Vec<_>>()
        .join(", ");
    let list_code = format!(
        "foreach ([{extension_list}] as $extension_name) {{ \
             $extension_item = new ReflectionExtension($extension_name); \
             foreach ($extension_item->getFunctions() as $function_item) {{ echo 'function ', $function_item->getName(), \"\\n\"; }} \
             foreach ($extension_item->getClassNames() as $class_name) {{ echo 'class ', $class_name, \"\\n\"; }} \
         }}"
    );
    let version_output = Command::new(&php_binary)
        .args(["-n", "-r", "echo PHP_VERSION;"])
        .output_within_limit()
        .unwrap_or_else(|run_error| panic!("{php_binary}: {run_error}"));
    assert_eq!(
        String::from_utf8_lossy(&version_output.stdout),
        "8.5.13",
        "the marks are for PHP 8.5.13"
    );
    let list_output = Command::new(&php_binary)
        .args(["-n", "-r", &list_code])
        .output_within_limit()
        .unwrap_or_else(|run_error| panic!("{php_binary}: {run_error}"));
    assert!(
        list_output.status.success() && list_output.stderr.is_empty(),
        "PHP could not list its core: {}",
        String::from_utf8_lossy(&list_output.stderr)
    );
    String::from_utf8(list_output.stdout).expect("PHP's names are ASCII")
}

fn read_marks_file() -> String {
    let marks_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dev-docs/04-compiler-blocker-marks.txt");
    std::fs::read_to_string(&marks_path)
        .unwrap_or_else(|read_error| panic!("{}: {read_error}", marks_path.display()))
}

#[test]
#[ignore = "needs PHP 8.5.13; run with --ignored"]
fn marks_every_core_name_of_php() {
    let mark_map = parse_mark_lines(&read_marks_file()).unwrap_or_else(|parse_error| {
        panic!("dev-docs/04-compiler-blocker-marks.txt: {parse_error}")
    });
    let listed_names = parse_listed_names(&list_core_names());
    let problem_items = compare_marks(&mark_map, &listed_names);
    assert!(
        problem_items.is_empty(),
        "the marks don't agree with PHP 8.5.13:\n{}",
        problem_items.join("\n")
    );
    for name_kind in ["function", "class"] {
        let kind_count = listed_names
            .iter()
            .filter(|listed_name| listed_name.name_kind == name_kind)
            .count();
        let blocking_count = mark_map
            .iter()
            .filter(|(marked_name, name_mark)| {
                marked_name.name_kind == name_kind && !name_mark.blocking_group_items.is_empty()
            })
            .count();
        println!(
            "PHP 8.5.13's core: {kind_count} {name_kind} names, {blocking_count} of them block compiler mode"
        );
    }
}

/// The marks file is well formed and marks no name twice, with or
/// without PHP.
#[test]
fn reads_the_marks_file() {
    let mark_map = parse_mark_lines(&read_marks_file()).unwrap_or_else(|parse_error| {
        panic!("dev-docs/04-compiler-blocker-marks.txt: {parse_error}")
    });
    // The ticket's own examples.
    let find_groups = |name_kind: &str, lower_name: &str| {
        mark_map
            .get(&MarkedName {
                name_kind: name_kind.to_string(),
                lower_name: lower_name.to_string(),
            })
            .map(|name_mark| name_mark.blocking_group_items.clone())
    };
    assert_eq!(find_groups("function", "strlen"), Some(Vec::new()));
    assert_eq!(find_groups("function", "call_user_func"), Some(vec![3]));
    assert_eq!(find_groups("function", "define"), Some(vec![3, 4]));
    assert_eq!(find_groups("class", "closure"), Some(vec![3]));
    assert_eq!(find_groups("class", "exception"), Some(vec![5, 6]));
}

/// A made-up name PHP lists with no mark fails the check, and so does a
/// mark for a name PHP doesn't have.
#[test]
fn fails_on_a_missing_or_extra_mark() {
    let mark_map = parse_mark_lines(
        "# a comment\nfunction strlen does-not-block\nfunction eval_made_up blocks 1\nclass Closure blocks 3\n",
    )
    .expect("well formed");
    let listed_names =
        parse_listed_names("function strlen\nclass Closure\nfunction nphp_unmarked\n");
    let problem_items = compare_marks(&mark_map, &listed_names);
    assert_eq!(
        problem_items,
        [
            "function nphp_unmarked has no mark",
            "function eval_made_up is marked, and PHP's core has no such function",
        ]
    );
    let agreeing_names =
        parse_listed_names("function STRLEN\nclass closure\nfunction eval_made_up\n");
    assert!(compare_marks(&mark_map, &agreeing_names).is_empty());
}

#[test]
fn refuses_wrong_mark_lines() {
    for (wrong_text, expected_problem) in [
        ("function strlen", "not \"kind name mark\""),
        ("method strlen does-not-block", "is not function or class"),
        ("function strlen blocks", "the mark is not"),
        ("function strlen blocks 9", "is not a group"),
        ("function strlen does-not-block 3", "the mark is not"),
        (
            "function strlen does-not-block\nfunction STRLEN blocks 1",
            "marked twice",
        ),
    ] {
        let parse_error = parse_mark_lines(wrong_text).expect_err(wrong_text);
        assert!(
            parse_error.contains(expected_problem),
            "{wrong_text:?}: {parse_error}"
        );
    }
}

/// The parts of the language an entry of the list can wait for (epic 15,
/// story 9).
const WAITING_PART_ITEMS: &[&str] = &[
    "arrays",
    "references",
    "classes",
    "exceptions",
    "built-in functions",
    "settings",
    "request data",
];

/// Every entry of the 8 groups in `dev-docs/04-compiler-blockers.md` is
/// resolved, or waits for one of [`WAITING_PART_ITEMS`]; each group has
/// its way described in `dev-docs/05-compiler-ways.md`.
#[test]
fn names_a_state_for_every_entry() {
    let docs_folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dev-docs");
    let list_text =
        std::fs::read_to_string(docs_folder.join("04-compiler-blockers.md")).expect("the list");
    let mut group_number = 0;
    let mut entry_count = 0;
    for list_line in list_text.lines() {
        if let Some(group_title) = list_line.strip_prefix("## Group ") {
            group_number = group_title
                .split(':')
                .next()
                .and_then(|number_text| number_text.parse::<u32>().ok())
                .expect("a group's number");
            continue;
        }
        if list_line.starts_with("## ") {
            group_number = 0;
        }
        let is_entry_row = group_number > 0
            && list_line.starts_with('|')
            && !list_line.starts_with("| Entry |")
            && !list_line.starts_with("|---");
        if !is_entry_row {
            continue;
        }
        entry_count += 1;
        let entry_state = list_line
            .trim_end_matches('|')
            .rsplit('|')
            .next()
            .expect("a state")
            .trim();
        let is_known_state = entry_state == "resolved"
            || entry_state
                .strip_prefix("waits for ")
                .is_some_and(|waiting_part| WAITING_PART_ITEMS.contains(&waiting_part));
        assert!(
            is_known_state,
            "group {group_number}: the state \"{entry_state}\" of {list_line}"
        );
    }
    // 89 entries when epic 15 ended: the parser must find them all.
    assert!(entry_count >= 89, "{entry_count} entries");
    let ways_text =
        std::fs::read_to_string(docs_folder.join("05-compiler-ways.md")).expect("the ways");
    for group_number in 1..=GROUP_COUNT {
        let way_heading = format!("\n## {group_number}. ");
        let way_start = ways_text
            .find(&way_heading)
            .unwrap_or_else(|| panic!("no way for group {group_number}"));
        let way_text = &ways_text[way_start + 1..];
        let way_text = &way_text[..way_text.find("\n## ").unwrap_or(way_text.len())];
        for part_title in [
            "**How it works",
            "**What it costs.**",
            "**What a later epic must not do.**",
        ] {
            assert!(
                way_text.contains(part_title),
                "group {group_number}: {part_title}"
            );
        }
    }
}
