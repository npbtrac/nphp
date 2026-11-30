# nphp

A new PHP engine written in Rust. It supports **PHP 8.4 and newer** (8.3 and
older are not supported) and aims to run real applications **unmodified**,
faster than the official PHP.

**First goal:** the latest **WordPress** and **Laravel** work correctly
behind a web server.

## Design

Unmodified WordPress and Laravel need *all* of PHP's dynamic behavior:
plugins and themes are `include`d by runtime paths, Blade templates are
compiled to PHP files and loaded on the fly, and both rely on `extract()`,
variable functions, `__call`/`__callStatic`, reflection and autoloaders.
A KPHP-style compiler that rejects dynamic features cannot run them.

So nphp is a **full engine** like Zend or HHVM. Speed comes from techniques
that keep exact PHP behavior:

```
.php file ──► lexer ──► parser ──► AST ──► bytecode compiler ──► bytecode (cached, like OPcache)
                                                                    │
                       ┌────────────────────────────────────────────┤
                       ▼                                            ▼
              interpreter (VM) ── hot code ──► type-specializing JIT (Cranelift)
                       │
                       ▼
        runtime: values, arrays, objects, GC + extensions in Rust
                       │
                       ▼
        SAPIs: CLI · FastCGI (nginx/Caddy) · built-in HTTP server
```

- **Exact PHP semantics.** Behavior must match `php` byte for byte,
  including warnings, deprecations and edge cases. Differential testing
  against real PHP is the source of truth.
- **PHP 8.4 onward only.** The target version (8.4 or 8.5, default 8.5) is
  an option, because 8.5 adds syntax such as `|>` and `(void)` that 8.4
  rejects. Nothing older than 8.4 is supported.
- **Rust-native extensions.** Extensions are reimplemented in Rust rather
  than loading Zend C extensions, prioritized by what WordPress and Laravel
  actually call.
- **Performance later, correctness first.** First an interpreter with inline
  caches, then type inference and a Cranelift JIT. An optional ahead-of-time
  mode (KPHP-style) can come once the engine is complete.

## Crates

| Crate | Status | Purpose |
|---|---|---|
| `nphp_syntax` | in progress | Lossless lexer (done), parser (next) |
| `nphp_cli` | in progress | The `nphp` command |
| `nphp_compiler` | planned | AST → bytecode |
| `nphp_vm` | planned | Bytecode interpreter |
| `nphp_runtime` | planned | Values, strings, arrays, objects, references, GC |
| `nphp_ext_*` | planned | Extensions: standard, pcre, json, mbstring, pdo, mysqli, ... |
| `nphp_sapi` | planned | CLI, FastCGI, built-in HTTP server |
| `nphp_jit` | planned | Cranelift JIT |

## Extensions required for the first goal

Taken from Laravel's server requirements, WordPress's hosting handbook and
what Composer and PHPUnit need:

- **Core:** Core, standard, date, pcre, json, ctype, hash, filter, spl,
  reflection, random, tokenizer
- **Text:** mbstring, iconv
- **Data and web:** session, pdo, pdo_mysql, pdo_sqlite, mysqli, curl,
  openssl, zlib, fileinfo
- **XML:** libxml, dom, simplexml, xml, xmlreader, xmlwriter
- **Other:** bcmath, sodium, zip, phar (Composer)
- **Later:** intl, gd/imagick (WordPress media), opcache-compatible stats

## Roadmap to the first goal

1. **Parser.** Full PHP 8.4 and 8.5 syntax. Parse php-src's `Zend/tests`, WordPress,
   and Laravel with all its `vendor/` dependencies without errors.
2. **Core engine.** Bytecode compiler and VM covering the whole language:
   values, copy-on-write arrays, references, functions, closures, classes,
   interfaces, traits, enums, property hooks, exceptions, generators, fibers.
   Measure the pass rate on php-src's `.phpt` tests.
3. **Composer and PHPUnit run.** Enough of the standard library for
   `composer install` and PHPUnit. This unlocks running each framework's own
   test suite.
4. **Laravel.** `artisan` works, a fresh Laravel app serves pages, and the
   `laravel/framework` test suite passes.
5. **WordPress.** Install, admin and front end work on MySQL, and the
   WordPress PHPUnit suite passes.
6. **Web server.** FastCGI for nginx/Caddy, plus `nphp serve` (a built-in
   HTTP server with a worker pool and a bytecode cache).
7. **Speed.** Inline caches, type inference and the Cranelift JIT. Benchmark
   against `php` with OPcache and JIT enabled.

## Usage

```sh
cargo build
cargo run -p nphp_cli -- lex tests/fixtures/php84/hello.php
cargo run -p nphp_cli -- lex --all tests/fixtures/php84/hello.php     # include whitespace/comments
cargo run -p nphp_cli -- lex --php 8.4 tests/fixtures/php84/hello.php # lex as PHP 8.4
```

## Testing

```sh
cargo test
```

Test fixtures live in `tests/fixtures/`. Files in `php84/` are valid in PHP
8.4 and later; files in `php85/` need PHP 8.5. Each fixture is:

- lexed for every supported version it allows, with no errors, and checked
  to rebuild the exact source;
- compared with its token snapshot (`<name>.tokens`). After an intended
  change, run `UPDATE_SNAPSHOTS=1 cargo test` and review the diff;
- compared token by token with PHP's own `token_get_all()`, using every
  PHP 8.4+ binary found on `PATH` (`php`, `php8.4`, `php8.5`). Set
  `NPHP_REQUIRE_PHP=1` (for example in CI) to fail instead of skipping when
  no PHP binary is found.

## License

nphp is licensed under the [BSD 3-Clause License](LICENSE). PHP's own license
is BSD-3-Clause plus a few terms specific to the PHP Group, and the
[PHP License Update RFC](https://wiki.php.net/rfc/php_license_update) proposes
moving PHP 9 to plain BSD-3-Clause.
