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
const FIXTURE_SETS: &[(&str, PhpVersion)] = &[("php85", PhpVersion::Php85)];

struct Fixture {
    path: PathBuf,
    min_version: PhpVersion,
    src: Vec<u8>,
}

fn fixtures() -> Vec<Fixture> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let mut out = Vec::new();
    for &(dir, min_version) in FIXTURE_SETS {
        let mut paths: Vec<PathBuf> = fs::read_dir(root.join(dir))
            .unwrap_or_else(|e| panic!("cannot read fixtures/{dir}: {e}"))
            .map(|entry| entry.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "php"))
            .collect();
        paths.sort();
        for path in paths {
            let src = fs::read(&path).unwrap();
            out.push(Fixture {
                path,
                min_version,
                src,
            });
        }
    }
    assert!(!out.is_empty(), "no fixtures found");
    out
}

fn name(path: &Path) -> String {
    let parent = path
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_string_lossy();
    format!("{parent}/{}", path.file_name().unwrap().to_string_lossy())
}

#[test]
fn fixtures_lex_without_errors_and_losslessly() {
    for fixture in fixtures() {
        for &version in PhpVersion::SUPPORTED_VERSION_ITEMS
            .iter()
            .filter(|&&v| v >= fixture.min_version)
        {
            let result = lex_source_with_version(&fixture.src, version);
            let lines = LineIndex::new(&fixture.src);
            let errors: Vec<String> = result
                .error_items
                .iter()
                .map(|e| {
                    let (line, col) = lines.find_line_column(e.source_span.start_offset);
                    format!("{line}:{col}: {}", e.error_message)
                })
                .collect();
            assert!(
                errors.is_empty(),
                "{} (PHP {version}) has lex errors:\n{}",
                name(&fixture.path),
                errors.join("\n")
            );

            let rebuilt: Vec<u8> = result
                .token_items
                .iter()
                .flat_map(|t| t.get_source_text(&fixture.src).to_vec())
                .collect();
            assert!(
                rebuilt == fixture.src,
                "{} (PHP {version}) is not lossless",
                name(&fixture.path)
            );
        }
    }
}

#[test]
fn fixtures_parse_without_errors() {
    for fixture in fixtures() {
        for &version in PhpVersion::SUPPORTED_VERSION_ITEMS
            .iter()
            .filter(|&&v| v >= fixture.min_version)
        {
            let result = parse_source_with_version(&fixture.src, version);
            let lines = LineIndex::new(&fixture.src);
            let errors: Vec<String> = result
                .error_items
                .iter()
                .map(|e| {
                    let (line, col) = lines.find_line_column(e.source_span.start_offset);
                    format!("{line}:{col}: {}", e.error_message)
                })
                .collect();
            assert!(
                errors.is_empty(),
                "{} (PHP {version}) has parse errors:\n{}",
                name(&fixture.path),
                errors.join("\n")
            );
            assert!(!result.source_file.stmt_items.is_empty());
        }
    }
}

/// One line per non-whitespace token: `line:col Kind "text"`.
fn render(src: &[u8], tokens: &[PhpToken]) -> String {
    let lines = LineIndex::new(src);
    let mut out = String::new();
    for t in tokens
        .iter()
        .filter(|t| t.token_kind != TokenKind::Whitespace)
    {
        let (line, col) = lines.find_line_column(t.source_span.start_offset);
        let text = String::from_utf8_lossy(t.get_source_text(src));
        out.push_str(&format!("{line}:{col} {:?} {text:?}\n", t.token_kind));
    }
    out
}

#[test]
fn fixtures_match_snapshots() {
    let update = std::env::var_os("UPDATE_SNAPSHOTS").is_some();
    let mut mismatched = Vec::new();
    for fixture in fixtures() {
        let actual = render(
            &fixture.src,
            &lex_source_with_version(&fixture.src, fixture.min_version).token_items,
        );
        let snapshot = fixture.path.with_extension("tokens");
        if update {
            fs::write(&snapshot, &actual).unwrap();
            continue;
        }
        match fs::read_to_string(&snapshot) {
            Ok(expected) if expected == actual => {}
            Ok(expected) => {
                let line = expected
                    .lines()
                    .zip(actual.lines())
                    .position(|(e, a)| e != a)
                    .unwrap_or(expected.lines().count().min(actual.lines().count()));
                mismatched.push(format!(
                    "{}: first difference at snapshot line {}\n  expected: {}\n  actual:   {}",
                    name(&fixture.path),
                    line + 1,
                    expected.lines().nth(line).unwrap_or("<end>"),
                    actual.lines().nth(line).unwrap_or("<end>"),
                ));
            }
            Err(_) => mismatched.push(format!("{}: snapshot missing", name(&fixture.path))),
        }
    }
    assert!(
        mismatched.is_empty(),
        "{}\n\nIf the change is intended, run `UPDATE_SNAPSHOTS=1 cargo test` and review the diff.",
        mismatched.join("\n")
    );
}

// ---------------------------------------------------------------------------
// Comparison against PHP's own lexer
// ---------------------------------------------------------------------------

/// A token in a form both lexers can agree on.
#[derive(Debug, PartialEq, Eq)]
struct Normalized {
    name: String,
    text: Vec<u8>,
}

/// Every supported PHP binary on `PATH`, one per version.
fn installed_phps() -> Vec<(String, PhpVersion)> {
    let mut found: Vec<(String, PhpVersion)> = Vec::new();
    let candidates = ["php".to_string()].into_iter().chain(
        PhpVersion::SUPPORTED_VERSION_ITEMS
            .iter()
            .map(|v| format!("php{v}")),
    );
    for binary in candidates {
        if let Some(version) = php_version(&binary)
            && !found.iter().any(|(_, v)| *v == version)
        {
            found.push((binary, version));
        }
    }
    found.sort_by_key(|(_, v)| *v);
    found
}

fn php_version(binary: &str) -> Option<PhpVersion> {
    let out = Command::new(binary)
        .args(["-r", "echo PHP_MAJOR_VERSION, '.', PHP_MINOR_VERSION;"])
        .output()
        .ok()?;
    let version = String::from_utf8(out.stdout).ok()?;
    PhpVersion::parse_version_text(version.trim()).or_else(|| {
        // Newer than anything we know: treat it as the latest we support.
        let (major, minor) = version.trim().split_once('.')?;
        let newer = (major.parse::<u32>().ok()?, minor.parse::<u32>().ok()?) > (8, 5);
        newer.then_some(PhpVersion::LATEST_VERSION)
    })
}

const DUMP_TOKENS: &str = r#"
foreach (token_get_all(file_get_contents($argv[1])) as $t) {
    if (is_array($t)) {
        echo token_name($t[0]), "\t", bin2hex($t[1]), "\n";
    } else {
        echo $t, "\t", bin2hex($t), "\n";
    }
}
"#;

fn php_tokens(binary: &str, path: &Path) -> Vec<Normalized> {
    let out = Command::new(binary)
        .arg("-r")
        .arg(DUMP_TOKENS)
        .arg("--")
        .arg(path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "php failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let raw: Vec<(String, Vec<u8>)> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| {
            let (name, hex) = line.rsplit_once('\t').unwrap();
            let text = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect();
            (name.to_string(), text)
        })
        .collect();

    // PHP splits interpolated strings and heredocs into many tokens; nphp
    // keeps each as one token. Merge PHP's pieces back together.
    let mut out = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let (name, text) = &raw[i];
        let end_marker = match name.as_str() {
            "\"" => Some("\""),
            "`" => Some("`"),
            "T_START_HEREDOC" => Some("T_END_HEREDOC"),
            _ => None,
        };
        if let Some(end) = end_marker {
            let mut merged = text.clone();
            i += 1;
            while i < raw.len() {
                merged.extend_from_slice(&raw[i].1);
                i += 1;
                if raw[i - 1].0 == end {
                    break;
                }
            }
            let category = match name.as_str() {
                "`" => "SHELL",
                "T_START_HEREDOC" => "HEREDOC",
                _ => "STRING",
            };
            out.push(Normalized {
                name: category.into(),
                text: merged,
            });
            continue;
        }
        let name = match name.as_str() {
            "T_CONSTANT_ENCAPSED_STRING" => "STRING",
            // PHP 8.1 splits `&` by what follows; nphp leaves that to the parser.
            "T_AMPERSAND_FOLLOWED_BY_VAR_OR_VARARG"
            | "T_AMPERSAND_NOT_FOLLOWED_BY_VAR_OR_VARARG" => "&",
            other => other,
        };
        out.push(Normalized {
            name: name.into(),
            text: text.clone(),
        });
        i += 1;
    }
    out
}

fn nphp_tokens(src: &[u8], version: PhpVersion) -> Vec<Normalized> {
    lex_source_with_version(src, version)
        .token_items
        .iter()
        .filter(|t| t.token_kind != TokenKind::Eof)
        .map(|t| {
            let text = t.get_source_text(src).to_vec();
            let name = match t.token_kind {
                TokenKind::SingleQuotedString | TokenKind::DoubleQuotedString => "STRING".into(),
                TokenKind::BacktickString => "SHELL".into(),
                TokenKind::Heredoc | TokenKind::Nowdoc => "HEREDOC".into(),
                kind => match kind.get_php_name() {
                    Some(name) => name.into(),
                    None => String::from_utf8_lossy(&text).into_owned(),
                },
            };
            Normalized { name, text }
        })
        .collect()
}

#[test]
fn fixtures_match_php_token_get_all() {
    let phps = installed_phps();
    if phps.is_empty() {
        assert!(
            std::env::var_os("NPHP_REQUIRE_PHP").is_none(),
            "NPHP_REQUIRE_PHP is set but no PHP 8.5+ binary was found on PATH"
        );
        eprintln!("skipping: no PHP 8.5+ binary on PATH");
        return;
    }
    for (binary, php) in &phps {
        compare_with_php(binary, *php);
    }
}

fn compare_with_php(binary: &str, php: PhpVersion) {
    let mut compared = 0;
    for fixture in fixtures() {
        if php < fixture.min_version {
            continue;
        }
        let expected = php_tokens(binary, &fixture.path);
        let actual = nphp_tokens(&fixture.src, php);
        if let Some(i) =
            (0..expected.len().max(actual.len())).find(|&i| expected.get(i) != actual.get(i))
        {
            let show = |t: Option<&Normalized>| match t {
                Some(t) => format!("{} {:?}", t.name, String::from_utf8_lossy(&t.text)),
                None => "<end>".into(),
            };
            panic!(
                "{}: token {i} differs from PHP {php}\n  php:  {}\n  nphp: {}",
                name(&fixture.path),
                show(expected.get(i)),
                show(actual.get(i)),
            );
        }
        compared += 1;
    }
    eprintln!("compared {compared} fixtures against PHP {php} ({binary})");
}
