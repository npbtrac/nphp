# nphp

A new PHP engine written in Rust. It supports **PHP 8.5 and newer** (8.4 and
older are not supported) and aims to run real applications **unmodified**,
faster than the official PHP.

**First goal:** **WordPress 7+** and **Laravel 13+** work correctly behind a
web server, on PHP 8.5+. There is no backward compatibility: PHP 8.4 and
older, WordPress 6.x and older, and Laravel 12 and older are not supported.

## Pinned targets

Every result and every comparison uses these exact versions. They are
updated deliberately, in one commit, with the results re-measured.

| Target | Pinned version | Where it comes from |
|---|---|---|
| PHP (the reference) | 8.5 (`php8.5`, `php-fpm8.5`) | the [ondrej/php PPA](https://launchpad.net/~ondrej/+archive/ubuntu/php) or Homebrew |
| WordPress | 7.1.5 | `https://wordpress.org/wordpress-7.1.5.tar.gz` |
| Laravel skeleton | `laravel/laravel` v13.11.0 | Packagist |
| Laravel framework | `laravel/framework` v13.44.1 | installed by the skeleton |
| php-src tests | `PHP-8.5` branch, `Zend/tests` | github.com/php/php-src |

What "working" means is written down as two acceptance checklists:
[Laravel](02-laravel-acceptance.md) and
[WordPress](03-wordpress-acceptance.md). Every item must first pass on
real PHP, using the [reference setup](04-reference-setup.md), before nphp
is held to it.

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
              interpreter (VM)          or          machine code (Cranelift, planned)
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
- **PHP 8.5 onward only.** nphp behaves like PHP 8.5; no older behavior is
  kept. When PHP 8.6 is released it is added as a new target version
  (`--php 8.6`), and syntax it adds is gated on it.
- **Rust-native extensions.** Extensions are reimplemented in Rust rather
  than loading Zend C extensions, prioritized by what WordPress and Laravel
  actually call.
- **Performance later, correctness first.** nphp will run a site in two
  modes on this one engine (epic 12, #79). First the interpreter is brought
  to PHP's own speed and memory. Then a whole site can be compiled to
  machine code with Cranelift, into one executable file that holds no
  interpreter. That mode refuses only code that arrives while the site
  runs, such as `eval`; every other feature compiles, unlike in a
  KPHP-style compiler. A JIT for long-running servers can reuse the same
  code generator later.

## Crates

| Crate | Status | Purpose |
|---|---|---|
| `nphp_syntax` | done | Lossless lexer and parser to AST, matching PHP 8.5 |
| `nphp_cli` | in progress | The `nphp` command |
| `nphp_compiler` | in progress | AST → bytecode (see [07-compiler-and-vm.md](07-compiler-and-vm.md)) |
| `nphp_vm` | in progress | Bytecode interpreter |
| `nphp_runtime` | done | Values, byte strings, copy-on-write arrays, objects, references, conversions and comparisons, the cycle collector (see [06-runtime.md](06-runtime.md)) |
| `nphp_ext_api` | in progress | The API every extension registers through (see [08-standard-library.md](08-standard-library.md)) |
| `nphp_ext_*` | in progress | Extensions: standard, pcre, json, mbstring, pdo, mysqli, ... |
| `nphp_sapi` | done | The layer every server shares: requests, limits, timeouts, the worker pool, FastCGI and HTTP parsing (the servers themselves, `nphp fpm`, `nphp-cgi`, `nphp serve` and `nphp -S`, are in `nphp_cli`; see [10-web-server.md](10-web-server.md)) |
| `nphp_bundle` | in progress | Site bundles: a folder's files compiled ahead of time into one file, for shared hosting (see [12-site-bundles.md](12-site-bundles.md)) |
| `nphp_jit` | planned | Machine code from Cranelift: for site executables first (#79), for a JIT later |

## Extensions required for the first goal

Taken from Laravel's server requirements, WordPress's hosting handbook and
what Composer and PHPUnit need:

- **Core:** Core, standard, date, pcre, json, ctype, hash, filter, spl,
  reflection, random, tokenizer
- **Text:** mbstring, iconv
- **Data and web:** session, pdo, pdo_mysql, pdo_sqlite, mysqli, curl,
  openssl, zlib, fileinfo
- **XML:** libxml, dom, simplexml, xml, xmlreader, xmlwriter, xsl
- **Other:** bcmath, sodium, zip, phar (Composer), gd (WordPress media),
  intl, ftp
- **Server:** Zend OPcache's API, on nphp's own bytecode cache
  ([10-web-server.md](10-web-server.md))
- **Later:** imagick (deferred by the owner on 2026-12-05: it would vendor
  ImageMagick)

## Roadmap to the first goal

1. **Parser.** ✅ Full PHP 8.5 syntax. Results (November 2026):
   - WordPress 7.1.5 and Laravel 13.44.1 with all of `vendor/`: 9,864
     files, 63 MB, parsed with no errors in under a second (~75 MB/s).
   - php-src `Zend/tests` (5,418 test programs): nphp's parser accepts and
     rejects exactly what PHP 8.5's parser does. The 646
     programs PHP rejects later, while compiling (such as `abstract final
     class`), are left to the compiler in step 2.
   - Nesting up to PHP's own limit (~10,000 levels) is accepted; deeper
     input is a clean error, never a crash.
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
6. **Web server.** ✅ `nphp fpm` (FastCGI for nginx and Caddy, as
   php-fpm), `nphp-cgi`, `nphp serve` (an HTTP server) and `nphp -S`, on
   one pool of worker threads sharing a bytecode cache, with PHP's request
   limits, the OPcache API, logs, signals and the status page
   ([10-web-server.md](10-web-server.md)). Then hardened (epic 9, December
   2026): header injection refused, size limits and timeouts, the FastCGI
   and HTTP parsers fuzzed, concurrency checks, a 30-minute soak with zero
   errors and flat memory on both apps, cycle collection for long-running
   scripts, and both apps checked from the command line
   ([11-serving-an-app.md](11-serving-an-app.md) has the guide and the
   results).

   Then shared hosting (epic 10, #20, in progress): `nphp compile` turns a
   site into bundle files, its layers, which a server runs with no
   parsing or compiling ([12-site-bundles.md](12-site-bundles.md)).
7. **Two run modes** (epic 12, #79), after the first release. Both work on
   shared hosting behind Apache and standalone:
   - **The interpreter**, as today: pages take no longer than on `php`
     with OPcache, and nphp uses less memory than `php`. In December 2026
     nphp is 2 to 12 times slower and uses about twice the memory
     ([10-web-server.md](10-web-server.md#part-b-of-epic-9-december-2026)).
   - **The site executable**: one command compiles a whole site to machine
     code, in one file with the runtime and the servers. Nothing is
     interpreted, so code that cannot be compiled ahead of time, such as
     `eval`, is an error when the site is built.

   Every step is measured against `php` with OPcache on and its JIT off,
   which is how PHP runs by default.

## Usage

```sh
cargo build
cargo run -p nphp_cli -- lex tests/fixtures/php85/hello_world.php
cargo run -p nphp_cli -- lex --all tests/fixtures/php85/hello_world.php     # include whitespace/comments
cargo run -p nphp_cli -- parse tests/fixtures/php85/hello_world.php         # print the syntax tree
cargo run -p nphp_cli -- check path/to/project                         # report syntax errors only
cargo run -p nphp_cli -- run path/to/script.php                        # run a script (Epic 4: in progress)
cargo run -p nphp_cli -- compile path/to/site -o site.nphpc            # compile a site into a bundle
```

`nphp` also takes the `php` command's own syntax, so it can stand in for
`php` (see [08-standard-library.md](08-standard-library.md#the-php-command-line)):

```sh
nphp script.php arg1 arg2        # $argv, $argc, $_SERVER as php sets them
nphp -r 'echo PHP_VERSION;'      # 8.5.13
nphp -n -d memory_limit=1G -l script.php
nphp -v                          # PHP 8.5.13 (cli) (built: ...)
nphp -m                          # the built-in extensions
nphp -S localhost:8000 -t public router.php   # the built-in web server
nphp fpm --listen 127.0.0.1:9000 --workers 8  # FastCGI for nginx, in place of php-fpm
nphp serve --listen 0.0.0.0:8080 --root public  # a production HTTP server
ln -s nphp php-cgi                            # php-cgi: CGI, or FastCGI with -b
```

## Testing

```sh
cargo test
```

Test fixtures live in `tests/fixtures/`, in one folder per PHP version
named after the oldest version they need: `php85/` holds code valid in PHP
8.5 and later. Each fixture is:

- lexed and parsed for every supported version it allows, with no errors,
  and checked to rebuild the exact source;
- compared with its token snapshot (`<name>.tokens`). After an intended
  change, run `UPDATE_SNAPSHOTS=1 cargo test` and review the diff;
- compared token by token with PHP's own `token_get_all()`, using every
  PHP 8.5+ binary found on `PATH` (`php`, `php8.5`). Set
  `NPHP_REQUIRE_PHP=1` (for example in CI) to fail instead of skipping when
  no PHP binary is found.

The parser also has its own tests:

- `crates/nphp_syntax/src/php_parser/tests.rs` checks precedence, strings and
  declarations by printing expressions as S-expressions, for example
  `1 + 2 * 3` as `(+ 1 (* 2 3))`;
- `crates/nphp_syntax/tests/syntax_vs_php.rs` runs about 140 valid and
  invalid snippets through both nphp and `php -l` (PHP's syntax checker),
  for every installed PHP 8.5+ binary. They must agree on every one.

Running PHP code is tested against real PHP too (see
[05-test-harness.md](05-test-harness.md)):

- every script in `tests/differential_run/` is run with `php` and with
  `nphp run`, and the output and exit code must match;
- php-src's `.phpt` tests are run with `tools/compare_phpt.py --run`, and
  every test in `tests/phpt_pass_list.txt` must keep passing.

### Real-world corpus

Large real-world code is downloaded into `corpus/` (git-ignored). Nothing
in it is executed: Composer runs with `--no-scripts --no-plugins`.

```sh
mkdir -p corpus
curl -sSfL https://wordpress.org/wordpress-7.1.5.tar.gz | tar -xz -C corpus
composer create-project laravel/laravel:13.11.0 corpus/laravel --no-scripts --no-plugins
git clone --depth 1 --branch PHP-8.5 --filter=blob:none --sparse \
    https://github.com/php/php-src.git corpus/php-src
git -C corpus/php-src sparse-checkout set Zend/tests tests/lang ext/standard/tests ext/pcre/tests ext/json/tests ext/ctype/tests ext/hash/tests ext/random/tests ext/filter/tests ext/uri/tests ext/spl/tests ext/date/tests

cargo build --release
target/release/nphp check corpus/wordpress corpus/laravel
python3 -I tools/compare_phpt.py --php php8.5 corpus/php-src/Zend/tests
```

PHPUnit's own test suite (unit and end-to-end tests) is run under both
engines and compared test by test with `tools/run_phpunit_suite.sh` (see
[09-phpunit-suite.md](09-phpunit-suite.md)).

`tools/compare_phpt.py` extracts the program from each `.phpt` test, asks
both `php -l` and `nphp check` whether it is valid, and lists every
disagreement. Syntax disagreements are parser bugs; compile-time errors are
listed separately. With `--run` it runs the tests instead (see
[05-test-harness.md](05-test-harness.md#php-src-tests)).

## License

nphp is licensed under the [BSD 3-Clause License](LICENSE). PHP's own license
is BSD-3-Clause plus a few terms specific to the PHP Group, and the
[PHP License Update RFC](https://wiki.php.net/rfc/php_license_update) proposes
moving PHP 9 to plain BSD-3-Clause.
