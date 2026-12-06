# How to start working on nphp

This guide takes you from a fresh machine to your first change. You don't
need to have built a compiler before: the project's author hadn't either.
What you need is curiosity, some Rust, and a working knowledge of PHP.

Read [00-overview.md](00-overview.md) first for the design and the roadmap.

## 1. Install the tools

| Tool | Version | Why |
|---|---|---|
| [Rust](https://rustup.rs) | 1.88 or newer | nphp is written in Rust |
| PHP CLI | 8.5 | the reference: tests compare nphp with real PHP |
| Git | any recent | |
| Python 3 | 3.8 or newer | `tools/compare_phpt.py` |
| Composer, curl | any recent | only to download the real-world corpus (step 6) |

**Rust:** install with [rustup](https://rustup.rs), then check:

```bash
rustc --version
```

**PHP:** nphp targets PHP 8.5 and newer, so install PHP 8.5. The tests
look for `php` and `php8.5` on your `PATH` and compare nphp with every PHP
8.5+ they find (an older `php` is ignored). Without one the comparison
tests are skipped, not failed, so you can still build and run everything.

- **Ubuntu/Debian:** the [ondrej/php PPA](https://launchpad.net/~ondrej/+archive/ubuntu/php)
  installs PHP 8.5 as `php8.5`, next to any other version you have:

  ```bash
  sudo add-apt-repository ppa:ondrej/php
  ```

  ```bash
  sudo apt install php8.5-cli
  ```

- **macOS:** `brew install php` installs the latest (8.5) as `php`.

- **Windows:** use [WSL](https://learn.microsoft.com/windows/wsl/) with
  Ubuntu and follow the Ubuntu steps.

Check what the tests will find:

```bash
php --version; php8.5 --version
```

## 2. Get the code and build it

```bash
git clone https://github.com/npbtrac/nphp.git
```

```bash
cd nphp && cargo build
```

The project is a Cargo workspace: one repository, several crates (Rust
packages) under `crates/`.

## 3. Try the `nphp` command

nphp can't run PHP code yet (that's roadmap step 2). Today it can show you
how it reads PHP, which is the best way to learn the code:

```bash
cargo run -q -p nphp_cli -- lex tests/fixtures/php85/hello_world.php
```

`lex` prints the **tokens**: the words and symbols of the file, such as
`Function "function"`, `Variable "$a"` or `Plus "+"`.

```bash
cargo run -q -p nphp_cli -- parse tests/fixtures/php85/hello_world.php
```

`parse` prints the **syntax tree** (AST): how those tokens fit together,
for example "a function named `add` whose body returns `$a + $b`".

```bash
cargo run -q -p nphp_cli -- check tests/fixtures
```

`check` parses every `.php` file in a folder and reports only syntax
errors. Try it on any PHP project you have.

Write a small PHP file of your own and run `lex` and `parse` on it. Change
one character and look at what changes. Ten minutes of this teaches more
than any explanation.

## 4. Run the tests

```bash
cargo test
```

All tests must pass before every commit. They include:

- **Unit tests** next to the code, for example
  `crates/nphp_syntax/src/php_parser/tests.rs`. Expressions are printed as
  S-expressions so precedence is easy to see: `1 + 2 * 3` is checked as
  `(+ 1 (* 2 3))`.
- **Fixture tests** (`crates/nphp_syntax/tests/fixture_test.rs`) over the PHP
  programs in `tests/fixtures/`: each must lex and parse without errors,
  match its saved token snapshot (`.tokens` file), and produce exactly the
  same tokens as PHP's own `token_get_all()`.
- **PHP comparison tests** (`crates/nphp_syntax/tests/syntax_vs_php.rs`):
  about 140 small programs, valid and invalid, checked with both nphp and
  `php -l`. They must agree on every one.
- **Differential tests** (`crates/nphp_cli/tests/differential_run_test.rs`):
  every script in `tests/differential_run/` is run with real PHP and with
  `nphp run`; the output and the exit code must be identical. Add a test
  by adding a `.php` file there. See [05-test-harness.md](05-test-harness.md).

Useful variations:

```bash
cargo test -p nphp_syntax precedence
```

runs only the tests whose name contains `precedence`.

```bash
NPHP_REQUIRE_PHP=1 cargo test
```

fails instead of skipping when no PHP binary is found. Use it when you want
to be sure the comparison tests really ran.

## 5. Find your way around the code

```
nphp/
├── crates/
│   ├── nphp_syntax/          lexer and parser
│   │   ├── src/php_token.rs      token kinds, keywords, PHP's T_* names
│   │   ├── src/php_lexer.rs      source bytes → tokens
│   │   ├── src/syntax_tree.rs    the syntax tree types
│   │   ├── src/php_parser/       tokens → syntax tree
│   │   │   ├── mod.rs            parser state, names, types, attributes, parameters
│   │   │   ├── stmt_parser.rs    statements: if, foreach, function, namespace, use...
│   │   │   ├── class_parser.rs   classes, interfaces, traits, enums, property hooks
│   │   │   ├── expr_parser.rs    expressions and operator precedence
│   │   │   ├── string_parser.rs  escapes, "$interpolation", heredoc indentation
│   │   │   └── tests.rs          parser unit tests
│   │   └── tests/                fixture and PHP comparison tests
│   ├── nphp_runtime/         PHP values, strings, arrays, objects, references,
│   │                         conversions and comparisons (see 06-runtime.md)
│   ├── nphp_compiler/        syntax tree → bytecode (see 07-compiler-and-vm.md)
│   ├── nphp_vm/              runs bytecode: operators, warnings, errors
│   ├── nphp_bundle/          site bundles: the file format, `nphp compile`'s
│   │                         folder scan and patterns (see 12-site-bundles.md)
│   └── nphp_cli/             the `nphp` command (`run_command.rs`: `nphp run`)
├── tests/fixtures/           PHP programs used by the parser tests
│   └── php85/                valid in PHP 8.5 and later
├── tests/differential_run/   scripts run with both php and nphp
├── tests/phpt_pass_list.txt  php-src tests nphp must keep passing
├── tests/phpt_server_pass_list.txt  the same, for tests that need MySQL or PostgreSQL
├── tools/compare_phpt.py     parses and runs php-src's tests with nphp
├── reference/                real PHP serving WordPress and Laravel
└── dev-docs/                 these documents
```

A suggested reading order:

1. `src/php_token.rs`: what a token is.
2. `src/php_lexer.rs`: how bytes become tokens. Start at `lex_php`.
3. `src/syntax_tree.rs`: skim the shapes of `StmtKind` and `ExprKind`.
4. `src/php_parser/expr_parser.rs`: the table at the top explains operator precedence,
   the heart of any parser.
5. `src/php_parser/stmt_parser.rs`: statements are the easiest part to follow.

**New to compilers?** [Crafting Interpreters](https://craftinginterpreters.com)
by Robert Nystrom is free online and explains lexing, parsing, syntax trees,
bytecode and virtual machines step by step: exactly the path nphp follows.
Chapters 4 to 6 (scanning and parsing) match the code that exists today;
chapters 14 onward (bytecode and a virtual machine) match roadmap step 2.

## 6. Optional: the real-world corpus

To check nphp against real code, download WordPress, Laravel and PHP's own
tests into `corpus/` (ignored by Git). Nothing in it is ever executed:
Composer runs with `--no-scripts --no-plugins`.

```bash
mkdir -p corpus && curl -sSfL https://wordpress.org/wordpress-7.1.5.tar.gz | tar -xz -C corpus
```

```bash
composer create-project laravel/laravel:13.11.0 corpus/laravel --no-scripts --no-plugins
```

```bash
git clone --depth 1 --branch PHP-8.5 --filter=blob:none --sparse https://github.com/php/php-src.git corpus/php-src && git -C corpus/php-src sparse-checkout set Zend/tests tests/lang ext/standard/tests ext/pcre/tests ext/json/tests ext/ctype/tests ext/hash/tests ext/random/tests ext/filter/tests ext/uri/tests ext/spl/tests ext/date/tests
```

Then:

```bash
cargo build --release && target/release/nphp check corpus/wordpress corpus/laravel
```

should report 0 errors, and

```bash
python3 -I tools/compare_phpt.py --php php8.5 corpus/php-src/Zend/tests
```

should report 0 parser bugs and 0 missed syntax errors. Its remaining
"compile errors" are programs PHP rejects while compiling, not parsing;
they are the work list for roadmap step 2.

To see WordPress and Laravel running on real PHP 8.5 behind nginx, the
setup nphp is compared with, follow [04-reference-setup.md](04-reference-setup.md).

## 7. How we work

The full rules for changes and pull requests, and what CI checks, are in
[CONTRIBUTING.md](../CONTRIBUTING.md). The most important ones:

### PHP is always right

nphp's goal is to behave exactly like PHP, so never guess what PHP does:
ask it. Before changing behavior, write a tiny program and run it:

```bash
php8.5 -l /tmp/test.php
```

checks syntax only, and

```bash
php8.5 -r 'var_dump(PHP_INT_MAX + 1);'
```

shows what PHP really computes (here: the integer overflows into a float). Then make nphp agree and add a test that
proves it. Many of nphp's bugs so far came from code written from memory
of how PHP "should" behave.

PHP checks some rules while *compiling* rather than parsing (for example
`abstract final class`). `php -l` reports both kinds; read its message:
"Parse error" belongs in the parser, "Fatal error" belongs in the compiler.

### Every change comes with a test

- **A bug fix:** first add the failing case to a test, then fix it.
- **New syntax:** add a snippet to `syntax_vs_php.rs`, and an S-expression
  test in `php_parser/tests.rs` if precedence or structure matters.
- **A new fixture:** put a runnable `.php` file in `tests/fixtures/php85/`,
  then create its token snapshot:

  ```bash
  UPDATE_SNAPSHOTS=1 cargo test
  ```

  Review the new `.tokens` file before committing. When an existing
  snapshot changes, read the diff: an unexpected change is a bug.

### Before you commit

```bash
cargo fmt --all && cargo clippy --workspace --all-targets && cargo test
```

All three must be clean. Keep commits focused, and explain *why* in the
commit message, not only what.

### Follow the roadmap

Work happens in roadmap order (see [00-overview.md](00-overview.md)):
the next step builds on the previous one. An idea for a later step, like
the web server, is welcome as an issue, but please don't start building it
early.

### Hostile input must never crash nphp

nphp will one day run behind web servers, so any input, however strange,
must produce an error rather than a crash or a hang. If you add recursion,
look at how `enter_nesting`/`leave_nesting` and `grow_stack` in `php_parser/mod.rs` keep deep
nesting safe.

## 8. Getting help

Open an issue on [GitHub](https://github.com/npbtrac/nphp/issues) for
bugs, questions and ideas. When reporting a difference from PHP, include
the smallest PHP program that shows it, the PHP version, and both outputs.
