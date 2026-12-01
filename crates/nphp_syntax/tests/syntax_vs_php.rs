//! Does nphp's parser accept and reject exactly what PHP does?
//!
//! Each snippet is checked with `php -l` (PHP's own syntax checker) for
//! every supported PHP binary on `PATH`, and nphp must agree.
//!
//! Only syntax is covered here. Errors PHP finds later while compiling
//! (such as `abstract final class`) are the compiler's job, not the
//! parser's, and are not listed.

use std::path::PathBuf;
use std::process::Command;

use nphp_syntax::{PhpVersion, parse_source_with_version};

const SNIPPET_ITEMS: &[&str] = &[
    // ---- Valid ----
    "<?php $a = [1, 2, 3][0];",
    "<?php echo new Foo()->bar();",
    "<?php $x = match(true) { default => 1 };",
    "<?php $x = match($a) { };",
    "<?php class A { public function __construct(public readonly int $x = 0) {} }",
    "<?php fn($x) => $x;",
    "<?php enum E: int { case A = 1; const B = self::A; }",
    "<?php $a?->b?->c();",
    "<?php echo <<<EOT\n  a\n  EOT;",
    "<?php echo <<<EOT\n    a\n  EOT;",
    "<?php $f = strlen(...);",
    "<?php abstract class A { abstract protected function f(): ?static; }",
    "<?php interface I { public string $p { get; } }",
    "<?php class P { public function __construct(public string $s { set => strtoupper($value); }) {} }",
    "<?php $a = &$b; $c = [&$a];",
    // Mixing `list()` and `[]` is a compile error, checked later by the compiler.
    "<?php list('a' => $x, 'b' => list($y, $z)) = $arr;",
    "<?php [, $second] = $pair;",
    "<?php try {} catch (A|B) {} finally {}",
    "<?php goto a; a: echo 1;",
    "<?php $s = \"{$a->b['c']->d()}\";",
    "<?php $s = \"$a[0] $a[k] $a[$i] $a->b ${c}\";",
    "<?php use A\\{B, C as D, function e};",
    "<?php namespace A { } namespace { }",
    "<?php $x = (int) '1' + (float) '2' . (string) 3;",
    "<?php declare(ticks=1) { echo 1; }",
    "<?php switch ($a): case 1: break; endswitch;",
    "<?php switch ($a) { case 1; default; }",
    "<?php $obj::class;",
    "<?php new class { use T { a as protected b; T::c insteadof U; } };",
    "<?php function f() { $a = yield $k => $v; yield from g(); }",
    "<?php echo $a <=> $b, $a ** -1, -$a ** 2;",
    "<?php static fn() => 1;",
    "<?php #[A(1), B] function f(#[C] $x) {}",
    "<?php final class A { final public const X = 1; }",
    "<?php class A { const int X = 1; }",
    "<?php $a = $b ?: $c ?: $d;",
    "<?php $a = $b ? $c : ($d ? $e : $f);",
    "<?php class A { public private(set) int $x; }",
    "<?php exit; die(1);",
    "<?php print 'a' . 'b';",
    "<?php $$a = 1; ${'b'} = 2; $c->{'d'} = 3;",
    "<?php foreach ($a as ['x' => $x]) {}",
    "<?php foreach ($a as $k => &$v) {}",
    "<?php $x = new readonly class {};",
    "<?php if ($a): elseif ($b): else: endif;",
    "<?php `ls`;",
    "<?php function f(): never { throw new E; }",
    "<?php $x = 1_000 + 0x1_F + 0b1_0 + 0o1_7 + 1.5_0 + 1e1_0;",
    "<?php echo \"\\400\";",
    "<?php $a = new $b->c;",
    "<?php $a = new (foo());",
    "<?php $a = new static::$builder($q); $b = new Foo::$c[0]->d;",
    "<?php $a = new Foo[0];",
    "<?php $a = new Foo->bar;",
    "<?php $x = $y instanceof static;",
    "<?php $x = isset($a, $b) && empty($c);",
    "<?php function &f(array &$a = [], ...$rest): ?A {}",
    "<?php interface I extends A, B {}",
    "<?php $a = include 'f.php';",
    "<?php $x = (function () { return 1; })();",
    "<?php class C { public function list() {} public static function new() {} }",
    "<?php $x->class; $x->list(); C::default(); C::new();",
    "<?php f(array: 1, list: 2);",
    "<?php __halt_compiler(); anything {{{ goes",
    "<?php echo 1 ?>\n<p>html</p><?= 2 ?>",
    "<?php $a = <<<'X'\n raw $b\n X;",
    "<?php echo \"a{$b[\"c\"]}d\";",
    "<?php enum Suit { case Hearts; public function color(): string { return 'Red'; } }",
    "<?php readonly class P { public function __construct(public int $x) {} }",
    "<?php $x = $a->b::c;",
    "<?php $f = fn(int|string $x): int|false => 1;",
    "<?php function f((A&B)|null $x) {}",
    "<?php $x = A::{'b'};",
    // ---- Valid: syntax added in PHP 8.5 ----
    "<?php $a = 'x' |> strtoupper(...);",
    "<?php (void) f();",
    "<?php #[Deprecated] const OLD = 1;",
    "<?php $b = clone($a, ['x' => 1]);",
    "<?php clone(...); clone(object: $a); clone($a,);",
    "<?php clone (new A)->z; clone($a)->foo();",
    "<?php clone($a, [])->foo();",
    // ---- Invalid ----
    "<?php $a = ;",
    "<?php 1 < 2 < 3;",
    "<?php $a == $b != $c;",
    "<?php echo 1 ? 2 : 3 ? 4 : 5;",
    "<?php f() = 1;",
    "<?php class { }",
    "<?php function () {}",
    "<?php $a = [1, 2;",
    "<?php if ($a) { ",
    "<?php new Foo->bar();",
    "<?php (unset) $a;",
    "<?php $a->;",
    "<?php fn($x) => ;",
    "<?php enum { }",
    "<?php echo 08;",
    "<?php echo 0o19;",
    "<?php $a = 1_000_;",
    "<?php $a = 1__0;",
    "<?php use function;",
    "<?php class A { public function }",
    "<?php $a = array(1, 2;",
    "<?php foreach ($a as) {}",
    "<?php echo \"{$a\";",
    "<?php $x = <<<EOT\n a\n  EOT;",
    "<?php echo \"\\u{zz}\";",
    "<?php $a = 1 +;",
    "<?php echo 'a' 'b';",
    "<?php try { }",
    "<?php switch ($a) { foo; }",
    "<?php class A extends B, C {}",
    "<?php $a = match($x) { 1 => };",
    "<?php class A { function __construct(var $x) {} }",
    "<?php global $$foo->bar;",
    "<?php readonly enum E {}",
    "<?php const exit = 1;",
    "<?php use Foo\\{};",
    "<?php use const Foo\\{A, const B};",
    "<?php unset(new Foo);",
    "<?php $x = (void) f();",
    "<?php for (; (void) true;);",
    "<?php trait T extends B {}",
    "<?php var_dump(list(1, 2));",
    "<?php function f() { const X = 1; }",
    "<?php class A { public ?static $x; }",
    "<?php function f(A|static $x) {}",
    "<?php class A { public function __construct(public ?static $x) {} }",
    "<?php class A { public const static|B C = B; public function f(): ?static {} }",
    "<?php $x = 100._0;",
    "<?php global $a, $$b, ${'c'};",
    "<?php class C { const LIST = 1; }",
    "<?php foreach ($a as list($x, list($y))) {} list($a, list($b)) = $c;",
    "<?php namespace A { const X = 1; use B; }",
];

fn find_installed_php_items() -> Vec<(String, PhpVersion)> {
    let mut found_items: Vec<(String, PhpVersion)> = Vec::new();
    let candidate_items = ["php".to_string()].into_iter().chain(
        PhpVersion::SUPPORTED_VERSION_ITEMS
            .iter()
            .map(|supported_version| format!("php{supported_version}")),
    );
    for binary_name in candidate_items {
        let Ok(command_output) = Command::new(&binary_name)
            .args(["-r", "echo PHP_MAJOR_VERSION, '.', PHP_MINOR_VERSION;"])
            .output()
        else {
            continue;
        };
        let Some(php_version) =
            PhpVersion::parse_version_text(String::from_utf8_lossy(&command_output.stdout).trim())
        else {
            continue;
        };
        if !found_items
            .iter()
            .any(|(_, found_version)| *found_version == php_version)
        {
            found_items.push((binary_name, php_version));
        }
    }
    found_items
}

fn check_php_accept(
    binary_name: &str,
    temp_dir: &std::path::Path,
    snippet_index: usize,
    snippet_text: &str,
) -> bool {
    let snippet_path: PathBuf = temp_dir.join(format!("snippet_{snippet_index}.php"));
    std::fs::write(&snippet_path, snippet_text).unwrap();
    let exit_status = Command::new(binary_name)
        .arg("-l")
        .arg(&snippet_path)
        .output()
        .unwrap()
        .status;
    exit_status.success()
}

#[test]
fn check_parser_agree_with_php_on_validity() {
    let installed_php_items = find_installed_php_items();
    if installed_php_items.is_empty() {
        assert!(
            std::env::var_os("NPHP_REQUIRE_PHP").is_none(),
            "NPHP_REQUIRE_PHP is set but no PHP 8.5+ binary was found on PATH"
        );
        eprintln!("skipping: no PHP 8.5+ binary on PATH");
        return;
    }
    let temp_dir = std::env::temp_dir().join(format!("nphp-syntax-test-{}", std::process::id()));
    std::fs::create_dir_all(&temp_dir).unwrap();

    let mut mismatch_items = Vec::new();
    for (binary_name, php_version) in &installed_php_items {
        for (snippet_index, snippet_text) in SNIPPET_ITEMS.iter().enumerate() {
            let is_php_ok = check_php_accept(binary_name, &temp_dir, snippet_index, snippet_text);
            let parse_result = parse_source_with_version(snippet_text.as_bytes(), *php_version);
            let is_nphp_ok = parse_result.error_items.is_empty();
            if is_php_ok != is_nphp_ok {
                let error_detail = match parse_result.error_items.first() {
                    Some(error_item) => format!("nphp error: {}", error_item.error_message),
                    None => "nphp found no error".into(),
                };
                mismatch_items.push(format!(
                    "PHP {php_version}: php {} but nphp {}: {snippet_text:?}\n    {error_detail}",
                    if is_php_ok { "accepts" } else { "rejects" },
                    if is_nphp_ok { "accepts" } else { "rejects" },
                ));
            }
        }
        eprintln!(
            "checked {} snippets against PHP {php_version} ({binary_name})",
            SNIPPET_ITEMS.len()
        );
    }
    let _ = std::fs::remove_dir_all(&temp_dir);
    assert!(
        mismatch_items.is_empty(),
        "{} mismatches:\n{}",
        mismatch_items.len(),
        mismatch_items.join("\n")
    );
}
