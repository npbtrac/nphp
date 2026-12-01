//! Lexer tests over the PHP files in `tests/fixtures/`.
//!
//! Fixtures live in one folder per PHP version, named after the oldest
//! version they need: `tests/fixtures/php85/` holds code valid in PHP 8.5
//! and later. When PHP 8.6 adds syntax, its fixtures go in `php86/`.
//!
//! Each fixture is checked four ways:
//! 1. It lexes without errors and losslessly, and parses without errors, for
//!    every PHP version it supports.
//! 2. Its tokens match the snapshot in `<name>.tokens`. Regenerate snapshots
//!    with `UPDATE_SNAPSHOTS=1 cargo test` and review the diff.
//! 3. Its tokens match PHP's own `token_get_all()`, for every supported PHP
//!    binary found on `PATH` (`php`, `php8.5`, ...). This is the
//!    source of truth. Set `NPHP_REQUIRE_PHP=1` to fail instead of skipping
//!    when no PHP binary is found.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use nphp_syntax::{
    LineIndex, PhpToken, PhpVersion, TokenKind, lex_source_with_version, parse_source_with_version,
};

/// Fixture folders and the oldest PHP version each one needs.
const FIXTURE_DIR_ITEMS: &[(&str, PhpVersion)] = &[("php85", PhpVersion::Php85)];

struct FixtureFile {
    fixture_path: PathBuf,
    min_version: PhpVersion,
    source_bytes: Vec<u8>,
}

fn load_fixture_items() -> Vec<FixtureFile> {
    let fixture_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let mut fixture_items = Vec::new();
    for &(dir_name, min_version) in FIXTURE_DIR_ITEMS {
        let mut path_items: Vec<PathBuf> = fs::read_dir(fixture_root.join(dir_name))
            .unwrap_or_else(|read_error| panic!("cannot read fixtures/{dir_name}: {read_error}"))
            .map(|dir_entry| dir_entry.unwrap().path())
            .filter(|entry_path| {
                entry_path
                    .extension()
                    .is_some_and(|file_extension| file_extension == "php")
            })
            .collect();
        path_items.sort();
        for fixture_path in path_items {
            let source_bytes = fs::read(&fixture_path).unwrap();
            fixture_items.push(FixtureFile {
                fixture_path,
                min_version,
                source_bytes,
            });
        }
    }
    assert!(!fixture_items.is_empty(), "no fixtures found");
    fixture_items
}

fn get_fixture_name(fixture_path: &Path) -> String {
    let parent_name = fixture_path
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_string_lossy();
    format!(
        "{parent_name}/{}",
        fixture_path.file_name().unwrap().to_string_lossy()
    )
}

#[test]
fn check_fixture_lex_without_error_and_losslessly() {
    for fixture_file in load_fixture_items() {
        for &php_version in PhpVersion::SUPPORTED_VERSION_ITEMS
            .iter()
            .filter(|&&supported_version| supported_version >= fixture_file.min_version)
        {
            let lex_result = lex_source_with_version(&fixture_file.source_bytes, php_version);
            let line_index = LineIndex::new(&fixture_file.source_bytes);
            let error_items: Vec<String> = lex_result
                .error_items
                .iter()
                .map(|error_item| {
                    let (line_number, column_number) =
                        line_index.find_line_column(error_item.source_span.start_offset);
                    format!(
                        "{line_number}:{column_number}: {}",
                        error_item.error_message
                    )
                })
                .collect();
            assert!(
                error_items.is_empty(),
                "{} (PHP {php_version}) has lex errors:\n{}",
                get_fixture_name(&fixture_file.fixture_path),
                error_items.join("\n")
            );

            let rebuilt_bytes: Vec<u8> = lex_result
                .token_items
                .iter()
                .flat_map(|token_item| {
                    token_item
                        .get_source_text(&fixture_file.source_bytes)
                        .to_vec()
                })
                .collect();
            assert!(
                rebuilt_bytes == fixture_file.source_bytes,
                "{} (PHP {php_version}) is not lossless",
                get_fixture_name(&fixture_file.fixture_path)
            );
        }
    }
}

#[test]
fn check_fixture_parse_without_error() {
    for fixture_file in load_fixture_items() {
        for &php_version in PhpVersion::SUPPORTED_VERSION_ITEMS
            .iter()
            .filter(|&&supported_version| supported_version >= fixture_file.min_version)
        {
            let parse_result = parse_source_with_version(&fixture_file.source_bytes, php_version);
            let line_index = LineIndex::new(&fixture_file.source_bytes);
            let error_items: Vec<String> = parse_result
                .error_items
                .iter()
                .map(|error_item| {
                    let (line_number, column_number) =
                        line_index.find_line_column(error_item.source_span.start_offset);
                    format!(
                        "{line_number}:{column_number}: {}",
                        error_item.error_message
                    )
                })
                .collect();
            assert!(
                error_items.is_empty(),
                "{} (PHP {php_version}) has parse errors:\n{}",
                get_fixture_name(&fixture_file.fixture_path),
                error_items.join("\n")
            );
            assert!(!parse_result.source_file.stmt_items.is_empty());
        }
    }
}

/// One line per non-whitespace token: `line:col Kind "text"`.
fn render_token_snapshot(source_bytes: &[u8], token_items: &[PhpToken]) -> String {
    let line_index = LineIndex::new(source_bytes);
    let mut snapshot_text = String::new();
    for token_item in token_items
        .iter()
        .filter(|token_item| token_item.token_kind != TokenKind::Whitespace)
    {
        let (line_number, column_number) =
            line_index.find_line_column(token_item.source_span.start_offset);
        let token_text = String::from_utf8_lossy(token_item.get_source_text(source_bytes));
        snapshot_text.push_str(&format!(
            "{line_number}:{column_number} {:?} {token_text:?}\n",
            token_item.token_kind
        ));
    }
    snapshot_text
}

#[test]
fn check_fixture_match_snapshot() {
    let should_update = std::env::var_os("UPDATE_SNAPSHOTS").is_some();
    let mut mismatch_items = Vec::new();
    for fixture_file in load_fixture_items() {
        let actual_text = render_token_snapshot(
            &fixture_file.source_bytes,
            &lex_source_with_version(&fixture_file.source_bytes, fixture_file.min_version)
                .token_items,
        );
        let snapshot_path = fixture_file.fixture_path.with_extension("tokens");
        if should_update {
            fs::write(&snapshot_path, &actual_text).unwrap();
            continue;
        }
        match fs::read_to_string(&snapshot_path) {
            Ok(expected_text) if expected_text == actual_text => {}
            Ok(expected_text) => {
                let line_offset = expected_text
                    .lines()
                    .zip(actual_text.lines())
                    .position(|(expected_line, actual_line)| expected_line != actual_line)
                    .unwrap_or(
                        expected_text
                            .lines()
                            .count()
                            .min(actual_text.lines().count()),
                    );
                mismatch_items.push(format!(
                    "{}: first difference at snapshot line {}\n  expected: {}\n  actual:   {}",
                    get_fixture_name(&fixture_file.fixture_path),
                    line_offset + 1,
                    expected_text.lines().nth(line_offset).unwrap_or("<end>"),
                    actual_text.lines().nth(line_offset).unwrap_or("<end>"),
                ));
            }
            Err(_) => mismatch_items.push(format!(
                "{}: snapshot missing",
                get_fixture_name(&fixture_file.fixture_path)
            )),
        }
    }
    assert!(
        mismatch_items.is_empty(),
        "{}\n\nIf the change is intended, run `UPDATE_SNAPSHOTS=1 cargo test` and review the diff.",
        mismatch_items.join("\n")
    );
}

// ---------------------------------------------------------------------------
// Comparison against PHP's own lexer
// ---------------------------------------------------------------------------

/// A token in a form both lexers can agree on.
#[derive(Debug, PartialEq, Eq)]
struct NormalizedToken {
    token_name: String,
    token_text: Vec<u8>,
}

/// Every supported PHP binary on `PATH`, one per version.
fn find_installed_php_items() -> Vec<(String, PhpVersion)> {
    let mut found_items: Vec<(String, PhpVersion)> = Vec::new();
    let candidate_items = ["php".to_string()].into_iter().chain(
        PhpVersion::SUPPORTED_VERSION_ITEMS
            .iter()
            .map(|supported_version| format!("php{supported_version}")),
    );
    for binary_name in candidate_items {
        if let Some(php_version) = read_php_version(&binary_name)
            && !found_items
                .iter()
                .any(|(_, found_version)| *found_version == php_version)
        {
            found_items.push((binary_name, php_version));
        }
    }
    found_items.sort_by_key(|(_, found_version)| *found_version);
    found_items
}

fn read_php_version(binary_name: &str) -> Option<PhpVersion> {
    let command_output = Command::new(binary_name)
        .args(["-r", "echo PHP_MAJOR_VERSION, '.', PHP_MINOR_VERSION;"])
        .output()
        .ok()?;
    let version_text = String::from_utf8(command_output.stdout).ok()?;
    PhpVersion::parse_version_text(version_text.trim()).or_else(|| {
        // Newer than anything we know: treat it as the latest we support.
        let (major_text, minor_text) = version_text.trim().split_once('.')?;
        let is_newer = (
            major_text.parse::<u32>().ok()?,
            minor_text.parse::<u32>().ok()?,
        ) > (8, 5);
        is_newer.then_some(PhpVersion::LATEST_VERSION)
    })
}

const DUMP_TOKEN_SCRIPT: &str = r#"
foreach (token_get_all(file_get_contents($argv[1])) as $t) {
    if (is_array($t)) {
        echo token_name($t[0]), "\t", bin2hex($t[1]), "\n";
    } else {
        echo $t, "\t", bin2hex($t), "\n";
    }
}
"#;

fn lex_with_php(binary_name: &str, fixture_path: &Path) -> Vec<NormalizedToken> {
    let command_output = Command::new(binary_name)
        .arg("-r")
        .arg(DUMP_TOKEN_SCRIPT)
        .arg("--")
        .arg(fixture_path)
        .output()
        .unwrap();
    assert!(
        command_output.status.success(),
        "php failed: {}",
        String::from_utf8_lossy(&command_output.stderr)
    );
    let raw_items: Vec<(String, Vec<u8>)> = String::from_utf8(command_output.stdout)
        .unwrap()
        .lines()
        .map(|output_line| {
            let (raw_name, hex_text) = output_line.rsplit_once('\t').unwrap();
            let raw_text = (0..hex_text.len())
                .step_by(2)
                .map(|hex_offset| {
                    u8::from_str_radix(&hex_text[hex_offset..hex_offset + 2], 16).unwrap()
                })
                .collect();
            (raw_name.to_string(), raw_text)
        })
        .collect();

    // PHP splits interpolated strings and heredocs into many tokens; nphp
    // keeps each as one token. Merge PHP's pieces back together.
    let mut token_items = Vec::new();
    let mut raw_index = 0;
    while raw_index < raw_items.len() {
        let (raw_name, raw_text) = &raw_items[raw_index];
        let end_marker = match raw_name.as_str() {
            "\"" => Some("\""),
            "`" => Some("`"),
            "T_START_HEREDOC" => Some("T_END_HEREDOC"),
            _ => None,
        };
        if let Some(end_name) = end_marker {
            let mut merged_text = raw_text.clone();
            raw_index += 1;
            while raw_index < raw_items.len() {
                merged_text.extend_from_slice(&raw_items[raw_index].1);
                raw_index += 1;
                if raw_items[raw_index - 1].0 == end_name {
                    break;
                }
            }
            let token_category = match raw_name.as_str() {
                "`" => "SHELL",
                "T_START_HEREDOC" => "HEREDOC",
                _ => "STRING",
            };
            token_items.push(NormalizedToken {
                token_name: token_category.into(),
                token_text: merged_text,
            });
            continue;
        }
        let token_name = match raw_name.as_str() {
            "T_CONSTANT_ENCAPSED_STRING" => "STRING",
            // PHP 8.1 splits `&` by what follows; nphp leaves that to the parser.
            "T_AMPERSAND_FOLLOWED_BY_VAR_OR_VARARG"
            | "T_AMPERSAND_NOT_FOLLOWED_BY_VAR_OR_VARARG" => "&",
            other_name => other_name,
        };
        token_items.push(NormalizedToken {
            token_name: token_name.into(),
            token_text: raw_text.clone(),
        });
        raw_index += 1;
    }
    token_items
}

fn lex_with_nphp(source_bytes: &[u8], php_version: PhpVersion) -> Vec<NormalizedToken> {
    lex_source_with_version(source_bytes, php_version)
        .token_items
        .iter()
        .filter(|token_item| token_item.token_kind != TokenKind::Eof)
        .map(|token_item| {
            let token_text = token_item.get_source_text(source_bytes).to_vec();
            let token_name = match token_item.token_kind {
                TokenKind::SingleQuotedString | TokenKind::DoubleQuotedString => "STRING".into(),
                TokenKind::BacktickString => "SHELL".into(),
                TokenKind::Heredoc | TokenKind::Nowdoc => "HEREDOC".into(),
                token_kind => match token_kind.get_php_name() {
                    Some(php_name) => php_name.into(),
                    None => String::from_utf8_lossy(&token_text).into_owned(),
                },
            };
            NormalizedToken {
                token_name,
                token_text,
            }
        })
        .collect()
}

#[test]
fn check_fixture_match_php_token_get_all() {
    let installed_php_items = find_installed_php_items();
    if installed_php_items.is_empty() {
        assert!(
            std::env::var_os("NPHP_REQUIRE_PHP").is_none(),
            "NPHP_REQUIRE_PHP is set but no PHP 8.5+ binary was found on PATH"
        );
        eprintln!("skipping: no PHP 8.5+ binary on PATH");
        return;
    }
    for (binary_name, php_version) in &installed_php_items {
        compare_with_php(binary_name, *php_version);
    }
}

fn compare_with_php(binary_name: &str, php_version: PhpVersion) {
    let mut compared_count = 0;
    for fixture_file in load_fixture_items() {
        if php_version < fixture_file.min_version {
            continue;
        }
        let expected_items = lex_with_php(binary_name, &fixture_file.fixture_path);
        let actual_items = lex_with_nphp(&fixture_file.source_bytes, php_version);
        if let Some(token_index) = (0..expected_items.len().max(actual_items.len()))
            .find(|&token_index| expected_items.get(token_index) != actual_items.get(token_index))
        {
            let show_token = |maybe_token: Option<&NormalizedToken>| match maybe_token {
                Some(normalized_token) => format!(
                    "{} {:?}",
                    normalized_token.token_name,
                    String::from_utf8_lossy(&normalized_token.token_text)
                ),
                None => "<end>".into(),
            };
            panic!(
                "{}: token {token_index} differs from PHP {php_version}\n  php:  {}\n  nphp: {}",
                get_fixture_name(&fixture_file.fixture_path),
                show_token(expected_items.get(token_index)),
                show_token(actual_items.get(token_index)),
            );
        }
        compared_count += 1;
    }
    eprintln!("compared {compared_count} fixtures against PHP {php_version} ({binary_name})");
}
