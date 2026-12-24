//! `nphp check` (epic 34, story 2) on small folders: what is on its list,
//! which names have another way, how names are looked up, its options and
//! exit codes, and what it does with broken and hostile files. The lists
//! of the two reference sites are in `site_list_test.rs`.
//!
//! The names nphp lacks are those of `gmp`, `ldap` and `tidy`, which no
//! epic of the roadmap brings.

mod common;
use common::RunLimit;

use std::path::{Path, PathBuf};
use std::process::Command;

/// What `nphp check` said.
struct CheckAnswer {
    exit_code: i32,
    output_text: String,
    error_text: String,
}

impl CheckAnswer {
    /// The names of one part of the list, `function gmp_add`, in its
    /// order.
    fn list_names(&self, is_optional: bool) -> Vec<String> {
        let (first_part, second_part) = self
            .output_text
            .split_once("and the files have another way")
            .unwrap_or((&self.output_text, ""));
        let list_text = if is_optional { second_part } else { first_part };
        list_text
            .lines()
            .take_while(|list_line| !list_line.starts_with("For compiler mode"))
            .filter_map(|list_line| list_line.strip_prefix("  "))
            .filter_map(|list_line| list_line.split_once(": "))
            .map(|(name_text, _)| name_text.to_string())
            .filter(|name_text| name_text.contains(' ') && !name_text.contains('/'))
            .collect()
    }
}

/// A folder of this test's own with these files.
fn create_site(site_name: &str, file_items: &[(&str, &[u8])]) -> PathBuf {
    let site_folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("site_check_test")
        .join(site_name);
    let _ = std::fs::remove_dir_all(&site_folder);
    std::fs::create_dir_all(&site_folder).expect("a folder for the test");
    for (file_name, file_bytes) in file_items {
        let file_path = site_folder.join(file_name);
        std::fs::create_dir_all(file_path.parent().expect("a folder")).expect("a folder");
        std::fs::write(file_path, file_bytes).expect("a file of the site");
    }
    site_folder
}

fn run_check(argument_items: &[&str]) -> CheckAnswer {
    let check_output = Command::new(env!("CARGO_BIN_EXE_nphp"))
        .arg("check")
        .args(argument_items)
        .output_within_limit()
        .expect("nphp runs");
    CheckAnswer {
        exit_code: check_output
            .status
            .code()
            .unwrap_or_else(|| panic!("nphp crashed: {argument_items:?}")),
        output_text: String::from_utf8(check_output.stdout).expect("the list is UTF-8"),
        error_text: String::from_utf8_lossy(&check_output.stderr).into_owned(),
    }
}

fn check_folder(site_folder: &Path) -> CheckAnswer {
    run_check(&[site_folder.to_str().expect("a UTF-8 path")])
}

/// Checks each code as a file of its own: the names it misses, and those
/// it has another way for.
fn assert_name_lists(site_name: &str, code_items: &[(&str, &[&str], &[&str])]) {
    for (code_text, missing_names, optional_names) in code_items {
        let file_code = format!("<?php\n{code_text}\n");
        let site_folder = create_site(site_name, &[("page.php", file_code.as_bytes())]);
        let check_answer = check_folder(&site_folder);
        assert!(
            !check_answer.output_text.contains("Not read"),
            "{code_text}\n{}",
            check_answer.output_text
        );
        assert_eq!(
            check_answer.list_names(false),
            *missing_names,
            "missing in: {code_text}\n{}",
            check_answer.output_text
        );
        assert_eq!(
            check_answer.list_names(true),
            *optional_names,
            "with another way in: {code_text}\n{}",
            check_answer.output_text
        );
        assert_eq!(
            check_answer.exit_code,
            i32::from(!missing_names.is_empty()),
            "{code_text}"
        );
    }
}

const ADD_NAME: &[&str] = &["function gmp_add"];

#[test]
fn lists_missing_names() {
    let site_folder = create_site(
        "missing_names",
        &[
            ("b.php", b"<?php\n\ngmp_add(1, 2);\necho GMP_ROUND_ZERO;\n"),
            (
                "a/first.php",
                b"<?php\n\n\nfunction f(GMP $x) { return gmp_add($x, 1); }\nini_set('ldap.max_links', 5);\n",
            ),
            ("notes.txt", b"<?php tidy_parse_string('');"),
        ],
    );
    let check_answer = check_folder(&site_folder);
    assert_eq!(
        check_answer.output_text,
        "Missing in nphp: 1 function, 1 class, 1 constant, 1 setting
gmp:
  function gmp_add: 2 files, first a/first.php:4
  class GMP: 1 file, first a/first.php:4
  constant GMP_ROUND_ZERO: 1 file, first b.php:4
ldap:
  setting ldap.max_links: 1 file, first a/first.php:5

2 files read.
"
        .replacen(
            "ldap:",
            "standard:\n  function ini_set: 1 file, first a/first.php:5\nldap:",
            {
                // Until nphp has `ini_set`, it is on the list too.
                usize::from(check_answer.output_text.contains("function ini_set:"))
            }
        )
        .replace(
            "1 function, 1 class",
            if check_answer.output_text.contains("function ini_set:") {
                "2 functions, 1 class"
            } else {
                "1 function, 1 class"
            }
        )
    );
    assert_eq!(check_answer.exit_code, 1);
}

#[test]
fn accepts_what_nphp_has() {
    let site_folder = create_site(
        "nothing_missing",
        &[(
            "page.php",
            b"<p><?php echo rand(1, 6), PHP_EOL, E_ALL, true ?></p>",
        )],
    );
    let check_answer = check_folder(&site_folder);
    assert_eq!(
        check_answer.output_text,
        "nphp has every name of PHP the files need.\n\n1 file read.\n"
    );
    assert_eq!(check_answer.exit_code, 0);
}

/// The names of the code, not what looks like them.
#[test]
fn finds_every_use() {
    let class_name: &[&str] = &["class GMP"];
    let constant_name: &[&str] = &["constant GMP_ROUND_ZERO"];
    assert_name_lists(
        "every_use",
        &[
            ("GMP_Add(1, 2);", ADD_NAME, &[]),
            ("\\gmp_add(1, 2);", ADD_NAME, &[]),
            ("$f = gmp_add(...);", ADD_NAME, &[]),
            ("echo \"{$a[gmp_add(1, 2)]}\";", ADD_NAME, &[]),
            ("echo <<<X\n  a {$a->b(gmp_add(1, 2))}\n  X;", ADD_NAME, &[]),
            ("#[A(gmp_add(1, 2))] class C {}", ADD_NAME, &[]),
            (
                "class C { public $x { get => gmp_add(1, 2); } }",
                ADD_NAME,
                &[],
            ),
            ("1 |> gmp_add(...);", ADD_NAME, &[]),
            ("new GMP;", class_name, &[]),
            ("new \\gmp();", class_name, &[]),
            ("echo GMP::class;", class_name, &[]),
            ("GMP::f();", class_name, &[]),
            ("class C extends GMP {}", class_name, &[]),
            ("class C implements A, GMP {}", class_name, &[]),
            ("interface C extends A, GMP {}", class_name, &[]),
            (
                "enum C: int implements GMP { case A = 1; }",
                class_name,
                &[],
            ),
            (
                "class C { use A, GMP { GMP::f insteadof A; } }",
                class_name,
                &[],
            ),
            ("new class extends GMP {};", class_name, &[]),
            ("function f(?GMP $x) {}", class_name, &[]),
            ("function f(): int|GMP {}", class_name, &[]),
            ("fn (A&GMP $x) => 1;", class_name, &[]),
            (
                "class C { private readonly null|(A&GMP) $x; }",
                class_name,
                &[],
            ),
            ("class C { const GMP X = 1; }", class_name, &[]),
            ("$x instanceof GMP;", class_name, &[]),
            ("try {} catch (A | GMP) {}", class_name, &[]),
            ("#[GMP] function f() {}", class_name, &[]),
            ("echo GMP_ROUND_ZERO;", constant_name, &[]),
            ("const X = [GMP_ROUND_ZERO => 1];", constant_name, &[]),
            ("function f($x = GMP_ROUND_ZERO) {}", constant_name, &[]),
            ("switch ($x) { case GMP_ROUND_ZERO: }", constant_name, &[]),
            ("echo gmp_round_zero, Gmp_Round_Zero;", &[], &[]),
            // Names that are not PHP's.
            (
                "$x->gmp_add(1); $x?->gmp_add(1); X::gmp_add(1); $gmp_add(1); new gmp_add(1);
                class C { function gmp_add() {} public $gmp; const GMP = 1, GMP_ROUND_ZERO = 2; }
                enum E { case GMP_ROUND_ZERO; } echo E::GMP_ROUND_ZERO, $x->GMP_ROUND_ZERO;
                f(gmp_add: 1, GMP_ROUND_ZERO: 2); GMP_ROUND_ZERO: goto GMP_ROUND_ZERO;
                $a = ['gmp_add' => 1]; echo \"gmp_add() GMP $a[GMP_ROUND_ZERO] $x->GMP_ROUND_ZERO\";
                /* gmp_add() */ # new GMP
                echo 'gmp_add()', <<<'X'\n gmp_add() {$x[gmp_add()]}\n X;",
                &[],
                &[],
            ),
            (
                "$x = 'gmp_add'; $x(1, 2); array_map('gmp_add', []);",
                &["function array_map"],
                &[],
            ),
            ("echo 1; __halt_compiler(); gmp_add(1, 2);", &[], &[]),
        ],
    );
}

#[test]
fn resolves_names_as_php() {
    assert_name_lists(
        "resolved_names",
        &[
            ("namespace A; gmp_add(1, 2);", ADD_NAME, &[]),
            ("namespace A; new GMP;", &[], &[]),
            ("namespace A; new \\GMP;", &["class GMP"], &[]),
            ("namespace A; use GMP; new gmp;", &["class GMP"], &[]),
            ("namespace A; use GMP as B; new b;", &["class GMP"], &[]),
            ("namespace A; use GMP as B; new GMP;", &[], &[]),
            ("use A\\GMP; new GMP;", &[], &[]),
            ("use GMP;", &[], &[]),
            ("namespace A; namespace\\gmp_add(1, 2);", &[], &[]),
            ("namespace A; B\\gmp_add(1, 2);", &[], &[]),
            ("namespace A; \\B\\gmp_add(1, 2);", &[], &[]),
            ("use function A\\f as gmp_add; GMP_ADD(1, 2);", &[], &[]),
            (
                "namespace A; use function gmp_add as f; F(1, 2);",
                ADD_NAME,
                &[],
            ),
            (
                "use const GMP_ROUND_ZERO as Z; echo Z;",
                &["constant GMP_ROUND_ZERO"],
                &[],
            ),
            ("use const GMP_ROUND_ZERO as Z; echo z;", &[], &[]),
            (
                "use LDAP\\{Connection, Result as R}; f(new R);",
                &["class LDAP\\Result"],
                &[],
            ),
            (
                "use LDAP as L; $x instanceof L\\Connection;",
                &["class LDAP\\Connection"],
                &[],
            ),
            (
                "use A\\{function gmp_add, const GMP_ROUND_ZERO}; gmp_add(GMP_ROUND_ZERO);",
                &[],
                &[],
            ),
            // A new namespace has no `use` yet.
            (
                "namespace A { use A\\GMP; new GMP; } namespace { new GMP; }",
                &["class GMP"],
                &[],
            ),
            // What the folder has in the namespace comes first.
            (
                "namespace A; function gmp_add() {} gmp_add(1, 2); \\gmp_sub(1, 2);",
                &["function gmp_sub"],
                &[],
            ),
            (
                "namespace A; const GMP_ROUND_ZERO = 1; class GMP {} echo GMP_ROUND_ZERO; new GMP;",
                &[],
                &[],
            ),
        ],
    );
}

/// The facts a condition gives, and where they hold.
#[test]
fn follows_checks() {
    let behind_check = |code_text: &'static str| (code_text, &[][..], ADD_NAME);
    let with_none = |code_text: &'static str| (code_text, ADD_NAME, &[][..]);
    // `function_exists` itself may be missing too: each code gets it from
    // a function of the folder's, as a polyfill would give it.
    let code_items = [
        behind_check("if (function_exists('gmp_add')) { gmp_add(1, 2); }"),
        behind_check("if (\\function_exists('\\GMP_add')) gmp_add(1, 2);"),
        behind_check("if (function_exists('gmp_add')): gmp_add(1, 2); endif;"),
        behind_check("if (!function_exists('gmp_add')) {} else { gmp_add(1, 2); }"),
        behind_check("if (!function_exists('gmp_add')) {} elseif (gmp_add(1, 2)) {}"),
        behind_check("if ($a) {} elseif (function_exists('gmp_add')) { gmp_add(1, 2); }"),
        behind_check("if (extension_loaded('GMP')) { gmp_add(1, 2); }"),
        behind_check("function f() { if (!extension_loaded('gmp')) { return; } gmp_add(1, 2); }"),
        behind_check("if (!function_exists('gmp_add')) { throw new A; } gmp_add(1, 2);"),
        behind_check("if (!function_exists('gmp_add')) { echo 1; exit(1); } gmp_add(1, 2);"),
        behind_check(
            "foreach ($a as $b) { if (!function_exists('gmp_add')) continue; gmp_add(1, 2); }",
        ),
        behind_check("while (1) { if (!function_exists('gmp_add')) { break; } gmp_add(1, 2); }"),
        behind_check(
            "function f($a) { if (!function_exists('gmp_add')) { if ($a) { return 1; } else { return 2; } } gmp_add(1, 2); }",
        ),
        behind_check("function_exists('gmp_add') && gmp_add(1, 2);"),
        behind_check("$a and function_exists('gmp_add') and gmp_add(1, 2);"),
        behind_check("!function_exists('gmp_add') || gmp_add(1, 2);"),
        behind_check("echo function_exists('gmp_add') ? gmp_add(1, 2) : 0;"),
        behind_check("echo !function_exists('gmp_add') ? 0 : gmp_add(1, 2);"),
        behind_check("if ($a && function_exists('gmp_add')) { gmp_add(1, 2); }"),
        behind_check("if (!($a || !function_exists('gmp_add'))) { gmp_add(1, 2); }"),
        behind_check("if (false !== function_exists('gmp_add')) { gmp_add(1, 2); }"),
        behind_check("if (function_exists('gmp_add') === true) { gmp_add(1, 2); }"),
        behind_check("if ($ok = function_exists('gmp_add')) { gmp_add(1, 2); }"),
        behind_check("function_exists('gmp_add') || die(); gmp_add(1, 2);"),
        behind_check("function_exists('gmp_add') or throw new A; gmp_add(1, 2);"),
        behind_check(
            "if (function_exists('gmp_add')) { $f = function () { return gmp_add(1, 2); }; }",
        ),
        behind_check("if (function_exists('gmp_add')) { function f() { gmp_add(1, 2); } }"),
        behind_check(
            "echo match (true) { function_exists('gmp_add') => gmp_add(1, 2), default => 0 };",
        ),
        behind_check(
            "if (defined('GMP_ROUND_ZERO') || function_exists('gmp_add')) { if (function_exists('gmp_add')) gmp_add(1, 2); }",
        ),
        behind_check(
            "try { if (!function_exists('gmp_add')) { return; } } finally { } gmp_add(1, 2);",
        ),
        // PHP 8.5.13 never gets there.
        behind_check("if (PHP_VERSION_ID < 80000) { gmp_add(1, 2); }"),
        behind_check(
            "if (version_compare(PHP_VERSION, '8.0', '>=')) { return; } if ($a) gmp_add(1, 2);",
        ),
        with_none("if (PHP_VERSION_ID >= 80000) { gmp_add(1, 2); }"),
        with_none("if (version_compare(PHP_VERSION, $v, '<')) { gmp_add(1, 2); }"),
        // Not sure, or not so.
        with_none("gmp_add(1, 2); if (function_exists('gmp_add')) {}"),
        with_none("if (function_exists('gmp_add')) {} gmp_add(1, 2);"),
        with_none("if (function_exists('gmp_add')) {} else { gmp_add(1, 2); }"),
        with_none("if (!function_exists('gmp_add')) { gmp_add(1, 2); }"),
        with_none("if (function_exists('gmp_sub')) { gmp_add(1, 2); }"),
        with_none("if (extension_loaded('ldap')) { gmp_add(1, 2); }"),
        with_none("if (function_exists($name)) { gmp_add(1, 2); }"),
        with_none("if ($a || function_exists('gmp_add')) { gmp_add(1, 2); }"),
        with_none("function_exists('gmp_add') || gmp_add(1, 2);"),
        with_none("if (!function_exists('gmp_add')) { echo 1; } gmp_add(1, 2);"),
        with_none("if (!function_exists('gmp_add')) { if ($a) { return; } } gmp_add(1, 2);"),
        with_none(
            "if (!function_exists('gmp_add')) { foreach ($a as $b) { return; } } gmp_add(1, 2);",
        ),
        with_none("if (!function_exists('gmp_add')) { goto x; } x: gmp_add(1, 2);"),
        with_none("if (!function_exists('gmp_add')) { return; } x: gmp_add(1, 2);"),
        with_none("$ok = function_exists('gmp_add'); if ($ok) { gmp_add(1, 2); }"),
        with_none("switch (true) { case function_exists('gmp_add'): gmp_add(1, 2); }"),
        // A function outside every block is there whatever ran before it.
        with_none("if (!function_exists('gmp_add')) { return; } function f() { gmp_add(1, 2); }"),
        with_none(
            "if (!function_exists('gmp_add')) { return; } class C { function f() { gmp_add(1, 2); } }",
        ),
    ];
    assert_name_lists_without_checks("checks", &code_items);
}

/// [`assert_name_lists`], when the functions that check are left out of
/// the lists: nphp lacks some of them still.
fn assert_name_lists_without_checks(site_name: &str, code_items: &[(&str, &[&str], &[&str])]) {
    const CHECK_NAMES: [&str; 9] = [
        "function function_exists",
        "function class_exists",
        "function interface_exists",
        "function trait_exists",
        "function enum_exists",
        "function extension_loaded",
        "function defined",
        "function version_compare",
        "constant PHP_VERSION",
    ];
    for (code_text, missing_names, optional_names) in code_items {
        let file_code = format!("<?php\n{code_text}\n");
        let site_folder = create_site(site_name, &[("page.php", file_code.as_bytes())]);
        let check_answer = check_folder(&site_folder);
        assert!(
            !check_answer.output_text.contains("Not read"),
            "{code_text}"
        );
        let list_others = |is_optional| {
            let mut name_items = check_answer.list_names(is_optional);
            name_items.retain(|name_text| {
                !CHECK_NAMES.contains(&name_text.as_str()) && name_text != "constant PHP_VERSION_ID"
            });
            name_items
        };
        assert_eq!(
            list_others(false),
            *missing_names,
            "missing in: {code_text}"
        );
        assert_eq!(
            list_others(true),
            *optional_names,
            "with another way in: {code_text}"
        );
    }
}

/// Classes, constants and what the folder declares itself.
#[test]
fn follows_other_checks() {
    let class_name: &[&str] = &["class GMP"];
    let constant_name: &[&str] = &["constant GMP_ROUND_ZERO"];
    assert_name_lists_without_checks(
        "other_checks",
        &[
            ("if (class_exists('GMP')) new GMP;", &[], class_name),
            (
                "if (class_exists(\\GMP::class, false)) new GMP;",
                &[],
                class_name,
            ),
            ("if (class_exists(GMP::class)) {}", &[], &[]),
            ("if (class_exists(GMP::class . 'x')) {}", class_name, &[]),
            (
                "if (interface_exists('gmp') && trait_exists('A') && enum_exists('B')) new GMP;",
                &[],
                class_name,
            ),
            (
                "if (defined('GMP_ROUND_ZERO')) echo GMP_ROUND_ZERO;",
                &[],
                constant_name,
            ),
            (
                "if (defined('gmp_round_zero')) echo GMP_ROUND_ZERO;",
                constant_name,
                &[],
            ),
            (
                "if (!class_exists('GMP')) return; class C extends GMP {}",
                &[],
                class_name,
            ),
            (
                "namespace A; use GMP; if (class_exists(GMP::class)) new GMP;",
                &[],
                class_name,
            ),
            // The site's own.
            (
                "if (!function_exists('gmp_add')) { function gmp_add() {} } gmp_add(1, 2);",
                &[],
                ADD_NAME,
            ),
            (
                "if (!defined('GMP_ROUND_ZERO')) define('GMP_ROUND_ZERO', 0); echo GMP_ROUND_ZERO;",
                &["function define"][..usize::from(is_define_missing())],
                constant_name,
            ),
            ("class GMP {} new GMP;", &[], class_name),
            // A polyfill for an earlier PHP declares nothing in 8.5.13.
            (
                "if (PHP_VERSION_ID < 80000) { function gmp_add() {} } gmp_add(1, 2);",
                ADD_NAME,
                &[],
            ),
        ],
    );
}

/// Whether nphp still lacks `define`.
fn is_define_missing() -> bool {
    let site_folder = create_site("define_function", &[("page.php", b"<?php define('A', 1);")]);
    check_folder(&site_folder).exit_code != 0
}

#[test]
fn lists_settings() {
    assert_name_lists_without_checks(
        "settings",
        &[
            (
                "return ini_get('ldap.max_links');",
                &["setting ldap.max_links"][..],
                &[][..],
            ),
            ("return ini_get('LDAP.max_links');", &[], &[]),
            ("return ini_get($name);", &[], &[]),
            ("return 'ldap.max_links';", &[], &[]),
            // nphp gives PHP's value of the core's settings.
            ("return ini_get('memory_limit');", &[], &[]),
        ],
    );
}

#[test]
fn lists_mode_uses() {
    let site_folder = create_site(
        "mode_uses",
        &[
            (
                "a.php",
                b"<?php\ninclude 'x.php';\nrequire __DIR__ . '/x' . '.php';\nrequire_once(__FILE__ . 'x');\necho X::$$name, $x->eval();\n",
            ),
            (
                "b.php",
                b"<?php\neval('');\n$$name = 1;\necho \"${$name}\";\ninclude $x;\n",
            ),
            ("c.php", b"<?php\nrequire_once dirname(__DIR__) . '/x.php';\nX::$$$name;\necho \"${name}\";"),
        ],
    );
    let output_text = check_folder(&site_folder).output_text;
    let (_, mode_text) = output_text
        .split_once("For compiler mode")
        .unwrap_or_else(|| panic!("{output_text}"));
    let mode_lines: Vec<&str> = mode_text
        .lines()
        .filter(|mode_line| mode_line.starts_with("  "))
        .collect();
    assert_eq!(
        mode_lines,
        [
            "  eval: 1 file, first b.php:2",
            "  include with a worked-out path: 2 files, first b.php:5",
            "  $$name: 2 files, first b.php:3",
        ]
    );
}

#[test]
fn reads_php_files_only() {
    let missing_code = b"<?php gmp_add(1, 2);";
    let site_folder = create_site(
        "file_endings",
        &[
            ("a.php", missing_code),
            ("b.INC", missing_code),
            ("c.phtml", missing_code),
            ("artisan", b"#!/usr/bin/env php\n<?php gmp_add(1, 2);"),
            ("start", missing_code),
            ("script", b"#!/bin/sh\necho '<?php gmp_add(1, 2);'\n"),
            ("d.html", missing_code),
            ("e.php.bak", missing_code),
            ("README", b"gmp_add"),
        ],
    );
    let output_text = check_folder(&site_folder).output_text;
    assert!(
        output_text.contains("gmp_add: 5 files, first a.php:1"),
        "{output_text}"
    );
    assert!(output_text.ends_with("\n5 files read.\n"), "{output_text}");
}

#[test]
fn leaves_folders_out() {
    let missing_code = b"<?php gmp_add(1, 2);";
    let site_folder = create_site(
        "left_out",
        &[
            ("a/x.php", missing_code),
            ("a/b/x.php", missing_code),
            ("ab/x.php", missing_code),
            ("c/x.php", missing_code),
        ],
    );
    let folder_text = site_folder.to_str().expect("a UTF-8 path");
    let full_path = format!("{folder_text}/c");
    for (left_out_items, file_count) in [
        (&["a"][..], 2),
        (&["a/b/"], 3),
        (&["./c/../a", &full_path], 1),
        (&["a", "ab", "c"], 0),
    ] {
        let mut argument_items = vec![folder_text];
        for left_out_text in left_out_items {
            argument_items.extend(["--leave-out", left_out_text]);
        }
        let check_answer = run_check(&argument_items);
        assert!(
            check_answer.output_text.ends_with(&format!(
                "\n{file_count} file{} read.\n",
                if file_count == 1 { "" } else { "s" }
            )),
            "{left_out_items:?}: {}",
            check_answer.output_text
        );
        assert_eq!(check_answer.exit_code, i32::from(file_count > 0));
    }
}

#[test]
fn refuses_wrong_use() {
    let site_folder = create_site("wrong_use", &[("page.php", b""), ("a/x.php", b"")]);
    let folder_text = site_folder.to_str().expect("a UTF-8 path");
    let file_path = format!("{folder_text}/page.php");
    let missing_path = format!("{folder_text}/missing");
    for argument_items in [
        &[][..],
        &[missing_path.as_str()],
        &[file_path.as_str()],
        &[folder_text, folder_text],
        &[folder_text, "--leave-out"],
        &[folder_text, "--leave-out", "missing"],
        &[folder_text, "--leave-out", "page.php"],
        &[folder_text, "--leave-out", ".."],
        &[folder_text, "--leave-out", "."],
        &[folder_text, "--format"],
        &[folder_text, "--format", "xml"],
        &[folder_text, "--format", "text", "--format", "json"],
        &[folder_text, "--quiet"],
    ] {
        let check_answer = run_check(argument_items);
        assert_eq!(check_answer.exit_code, 2, "{argument_items:?}");
        assert_eq!(check_answer.output_text, "", "{argument_items:?}");
        assert!(check_answer.error_text.contains("nphp check <folder>"));
    }
}

#[test]
fn prints_json() {
    let site_folder = create_site(
        "json_list",
        &[
            ("a\"b.php", b"<?php\ngmp_add(1, 2); new LDAP\\Result;\n$$x;"),
            ("b.php", b"<?php\nclass GMP {}\nnew GMP;\n)"),
        ],
    );
    let folder_text = site_folder.to_str().expect("a UTF-8 path");
    let check_answer = run_check(&["--format", "json", folder_text]);
    assert_eq!(
        check_answer.output_text,
        r#"{
  "files_read": 2,
  "missing": [
    {"name": "gmp_add", "kind": "function", "extension": "gmp", "files": 1, "first_file": "a\"b.php", "first_line": 2},
    {"name": "LDAP\\Result", "kind": "class", "extension": "ldap", "files": 1, "first_file": "a\"b.php", "first_line": 2}
  ],
  "missing_with_another_way": [
    {"name": "GMP", "kind": "class", "extension": "gmp", "files": 1, "first_file": "b.php", "first_line": 3, "other_way": "declared"}
  ],
  "compiler_mode": [
    {"name": "$$name", "files": 1, "first_file": "a\"b.php", "first_line": 3}
  ],
  "not_read": [
    {"file": "b.php", "line": 4, "reason": "PHP doesn't expect \")\" here"}
  ]
}
"#
    );
    assert_eq!(check_answer.exit_code, 1);
    let empty_folder = create_site("json_empty", &[]);
    let check_answer = run_check(&[
        empty_folder.to_str().expect("a UTF-8 path"),
        "--format",
        "json",
    ]);
    assert_eq!(
        check_answer.output_text,
        "{\n  \"files_read\": 0,\n  \"missing\": [],\n  \"missing_with_another_way\": [],\n  \"compiler_mode\": [],\n  \"not_read\": []\n}\n"
    );
    assert_eq!(check_answer.exit_code, 0);
}

/// A file PHP can't read is on the list, with its line and what it names
/// before that.
#[test]
fn names_broken_files() {
    for (file_code, fault_line) in [
        ("<?php\ngmp_add(1, 2);\nif (", 3),
        ("<?php\ngmp_add(1, 2); 'open", 2),
        ("<?php\ngmp_add(1, 2); \"open {$x", 2),
        ("<?php\ngmp_add(1, 2);\n/* open", 3),
        ("<?php\ngmp_add(1, 2);\necho <<<X\nopen", 4),
        ("<?php\ngmp_add(1, 2);\n\nclass { }", 4),
        ("<?php\ngmp_add(1, 2); }", 2),
        ("<?php\ngmp_add(1, 2);\n$a == $b == $c;", 3),
        ("<?php\ngmp_add(1, 2);\n08;", 3),
        ("<?php\ngmp_add(1, 2);\n\0", 3),
        ("<?php\ngmp_add(1, 2);\nf($a b);", 3),
    ] {
        let site_folder = create_site("broken_files", &[("page.php", file_code.as_bytes())]);
        let check_answer = check_folder(&site_folder);
        assert_eq!(check_answer.exit_code, 1, "{file_code}");
        assert_eq!(check_answer.list_names(false), ADD_NAME, "{file_code}");
        assert!(
            check_answer
                .output_text
                .contains(&format!("\n  page.php:{fault_line}: ")),
            "{file_code}\n{}",
            check_answer.output_text
        );
    }
    // Alone, it makes the check end with 1: nobody knows what it needs.
    let site_folder = create_site("broken_alone", &[("page.php", b"<?php )")]);
    assert_eq!(check_folder(&site_folder).exit_code, 1);
}

/// No nesting takes the stack, and none is passed by without a word.
#[test]
fn survives_deep_nesting() {
    const NESTING_COUNT: usize = 200_000;
    let mut file_items = Vec::new();
    for (file_index, (repeated_text, end_text)) in [
        ("(", ""),
        ("[", ""),
        ("f(", ""),
        ("!", "$a;"),
        ("-", "$a;"),
        ("{", ""),
        ("if ($a) ", ""),
        ("if ($a) {} else ", ""),
        ("while ($a): ", ""),
        ("function () { ", ""),
        ("fn () => ", "1;"),
        ("new class { function f() { ", ""),
        ("$a = ", "1;"),
        ("$a ?? ", "1;"),
        ("$a ** ", "1;"),
        ("$a ? ", ""),
        ("$a[", ""),
        ("$$", "a;"),
        ("${", ""),
        ("\"{$a[", ""),
        ("match ($a) { default => ", ""),
        ("#[A(", ""),
        ("yield ", ""),
        ("clone ", "$a;"),
        ("include ", "$a;"),
        ("list(", ""),
        ("try { ", ""),
        ("namespace A { ", ""),
        ("(int)", "$a;"),
        ("<<<X\n{$a[", ""),
        ("function f($a = ", ""),
        ("f(function_exists('gmp_add') && ", ""),
    ]
    .into_iter()
    .enumerate()
    {
        let file_code = format!("<?php {}{end_text}", repeated_text.repeat(NESTING_COUNT));
        file_items.push((format!("{file_index:02}.php"), file_code.into_bytes()));
    }
    let site_folder = create_site(
        "deep_nesting",
        &file_items
            .iter()
            .map(|(file_name, file_bytes)| (file_name.as_str(), file_bytes.as_slice()))
            .collect::<Vec<_>>(),
    );
    let check_answer = check_folder(&site_folder);
    assert_eq!(check_answer.exit_code, 1);
    for (file_name, _) in &file_items {
        // `$$$...a` nests nothing.
        if file_name != "17.php" {
            assert!(
                check_answer
                    .output_text
                    .contains(&format!("\n  {file_name}:")),
                "{file_name} is not on the list"
            );
        }
    }
}

/// Long code that nests nothing is read to its end, in a time that grows
/// with its length.
#[test]
fn reads_long_code() {
    const PART_COUNT: usize = 100_000;
    let long_code = [
        "<?php $a = 1".to_string(),
        " . 'x'".repeat(PART_COUNT),
        " + 1".repeat(PART_COUNT),
        " && $b".repeat(PART_COUNT),
        ";\nif ($a) {}".to_string(),
        " elseif (function_exists('gmp_add')) { gmp_sub(1, 2); }".repeat(PART_COUNT),
        "\n$a".to_string(),
        "->b()".repeat(PART_COUNT),
        ";\n".to_string(),
        "if (!function_exists('gmp_add')) { return; }\n".repeat(PART_COUNT),
        format!("gmp_add(1, 2); {}();\n", "x".repeat(4_000_000)),
        "gmp_sub(1, 2);".to_string(),
    ]
    .concat();
    let site_folder = create_site("long_code", &[("page.php", long_code.as_bytes())]);
    let check_answer = check_folder(&site_folder);
    assert!(
        !check_answer.output_text.contains("Not read"),
        "{}",
        check_answer.output_text
    );
    assert!(
        check_answer
            .list_names(false)
            .contains(&"function gmp_sub".to_string())
    );
    assert_eq!(check_answer.list_names(true), ADD_NAME);
}

/// Files cut at every byte, with bytes changed, and of random bytes: the
/// check always ends with a list.
#[test]
fn survives_random_files() {
    let whole_code = br#"<?php
namespace A\B; use C\{D, function e as f}; use const G;
#[H(1, name: 'x')] final class I extends J implements K { use L { L::m as private n; }
const int O = 1 << 2; public private(set) ?int $p = 0 { get => $this->p; set($v) { $this->p = $v; } }
abstract static function &q(int|(R&S) &...$t): static; }
if (!function_exists('gmp_add')): return; else: echo gmp_add(1, 2) ?: "a{$b['c']}d${e}f$g[0] $h->i \u{1F600}"; endif;
foreach ([1, ...$j] as ['k' => $l, , list($m)]) { $n ??= fn(int $o = 08.5e3) => $o |> strlen(...); }
echo <<<"P"
    q {$r->s("t")} \x41
    P . <<<'U'
    v
    U, `w $x`, match (true) { default, => throw new Y }, 0x1F_FF, 1.5e-3; ?> html <?= $z ?>
<?php enum E: string { case F = 'f'; } switch ($a) { case 1; default: } goto end; end: __halt_compiler(); data"#;
    let mut file_items: Vec<(String, Vec<u8>)> = (0..whole_code.len())
        .map(|cut_length| {
            (
                format!("cut{cut_length}.php"),
                whole_code[..cut_length].to_vec(),
            )
        })
        .collect();
    // xorshift: the same files on every run.
    let mut random_state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut take_random = |random_limit: usize| {
        random_state ^= random_state << 13;
        random_state ^= random_state >> 7;
        random_state ^= random_state << 17;
        (random_state % random_limit as u64) as usize
    };
    for file_index in 0..1500 {
        let mut changed_code = whole_code.to_vec();
        for _ in 0..=take_random(4) {
            let changed_offset = take_random(changed_code.len());
            match take_random(3) {
                0 => changed_code[changed_offset] = take_random(256) as u8,
                1 => {
                    changed_code.remove(changed_offset);
                }
                _ => {
                    let moved_length = take_random(40).min(changed_code.len() - changed_offset);
                    let moved_code =
                        changed_code[changed_offset..changed_offset + moved_length].to_vec();
                    let target_offset = take_random(changed_code.len());
                    changed_code.splice(target_offset..target_offset, moved_code);
                }
            }
        }
        file_items.push((format!("changed{file_index}.php"), changed_code));
        let mut random_code = b"<?php ".to_vec();
        random_code.extend((0..take_random(300)).map(|_| take_random(256) as u8));
        file_items.push((format!("random{file_index}.php"), random_code));
    }
    let site_folder = create_site(
        "random_files",
        &file_items
            .iter()
            .map(|(file_name, file_bytes)| (file_name.as_str(), file_bytes.as_slice()))
            .collect::<Vec<_>>(),
    );
    let check_answer = check_folder(&site_folder);
    assert_eq!(check_answer.exit_code, 1, "{}", check_answer.error_text);
    assert!(
        check_answer
            .output_text
            .ends_with(&format!("\n{} files read.\n", file_items.len()))
    );
    // The whole code itself is no broken file.
    let site_folder = create_site("whole_code", &[("page.php", whole_code)]);
    let output_text = check_folder(&site_folder).output_text;
    assert!(!output_text.contains("Not read"), "{output_text}");
}

#[cfg(unix)]
#[test]
fn stays_in_folder() {
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::symlink;

    let missing_code = b"<?php gmp_add(1, 2);";
    let outside_folder = create_site("outside_folder", &[("secret.php", missing_code)]);
    let site_folder = create_site(
        "links",
        &[("a/x.php", missing_code), ("plain.txt", missing_code)],
    );
    let create_link = |target_path: &Path, link_name: &str| {
        symlink(target_path, site_folder.join(link_name)).expect("a link");
    };
    create_link(Path::new(".."), "a/loop");
    create_link(Path::new("self.php"), "self.php");
    create_link(Path::new("a/x.php"), "same.php");
    create_link(Path::new("plain.txt"), "text.php");
    create_link(&outside_folder, "out");
    create_link(&outside_folder.join("secret.php"), "out.php");
    create_link(Path::new("nothing"), "gone.php");
    create_link(Path::new("nothing"), "gone.txt");
    let strange_name = std::ffi::OsString::from_vec(b"bad\xff\x1b[31m.php".to_vec());
    std::fs::write(site_folder.join(strange_name), b"<?php )").expect("a file");
    let pipe_made = Command::new("mkfifo")
        .arg(site_folder.join("pipe.php"))
        .status();
    let check_answer = check_folder(&site_folder);
    assert_eq!(check_answer.exit_code, 1);
    // a/x.php and text.php, which leads to a file with no ending of PHP's.
    assert!(
        check_answer
            .output_text
            .contains("gmp_add: 2 files, first a/x.php:1"),
        "{}",
        check_answer.output_text
    );
    let (_, unread_text) = check_answer
        .output_text
        .split_once("Not read, or not to the end:\n")
        .expect("files not read");
    let mut unread_lines: Vec<&str> = unread_text
        .split("\n\n")
        .next()
        .unwrap_or("")
        .lines()
        .collect();
    if pipe_made.is_ok_and(|exit_status| exit_status.success()) {
        unread_lines.retain(|unread_line| *unread_line != "  pipe.php: it is not a file");
        assert_eq!(unread_lines.len(), 5, "{unread_text}");
    }
    assert_eq!(
        unread_lines,
        [
            "  bad\u{fffd}\\u{1b}[31m.php:1: PHP doesn't expect \")\" here",
            "  gone.php: it is a link to nothing",
            "  out: it is a link that leads out of the folder",
            "  out.php: it is a link that leads out of the folder",
            "  self.php: it is a link to nothing",
        ]
    );
}
