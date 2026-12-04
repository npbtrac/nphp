# The test harness

Real PHP is the source of truth. Every program nphp runs is compared with
what `php` prints for it, automatically. There are two ways to do that,
and CI runs both on every pull request.

| | Differential tests | php-src tests |
|---|---|---|
| What | our own small scripts in `tests/differential_run/` | php-src's `.phpt` tests (`Zend/tests`, `tests/lang`) |
| Compared with | what real PHP prints for the same script | the expected output written in each test |
| Must pass | every one | every test in the pass list, `tests/phpt_pass_list.txt` |
| Run with | `cargo test` | `tools/compare_phpt.py --run` |

Both run PHP code with `nphp run`.

## The test environment image

Tests compare nphp with real PHP, so their results depend on which PHP
runs them. [`docker/Dockerfile`](../docker/Dockerfile) pins that
environment: the official `php:8.5.13-cli` image (by digest) with the
extensions and settings of the developers' PHP (Ubuntu's `php8.5-*`
packages from packages.sury.org, see [Running the tests without
Docker](#running-the-tests-without-docker)), Rust 1.100.1, Python and
Composer. CI's Rust tests and php-src jobs run in it,
and [`tools/run_in_docker.sh`](../tools/run_in_docker.sh) runs any command
in it locally:

```bash
tools/run_in_docker.sh cargo test
```

```bash
tools/run_in_docker.sh cargo build --release
```

```bash
tools/run_in_docker.sh python3 -I tools/compare_phpt.py --run --php php --root corpus/php-src --pass-list tests/phpt_pass_list.txt corpus/php-src/Zend/tests
```

- The first run builds the image (several minutes, the extensions are
  compiled); it is built again only when a file in `docker/` changes.
- The checkout is mounted at its own path and commands run as you, so
  the files they write are yours.
- Builds go to `target/docker` (and Cargo's downloads to
  `target/docker-cargo-home`), apart from builds on the host;
  `compare_phpt.py` finds nphp there by itself.
- `NPHP_REQUIRE_PHP=1` is set in the image.

Running PHP and nphp on the host still works and is quicker for a single
script. Use the image when results matter: before updating the pass list,
and whenever a test passes on one machine and fails on another (see
[flaky_tests.md](flaky_tests.md)). To change the PHP or Rust version,
edit `docker/Dockerfile` in a commit of its own and measure every result
again.

Docker needs access to its daemon: on Linux, add yourself to the
`docker` group (`sudo usermod -aG docker "$USER"`, then log in again).

### Running the tests without Docker

Docker uses a lot of memory and CPU, so day to day the tests can run on
the host, with the image kept for checking a result as CI will see it.
The image has the same PHP version, extensions and settings as Ubuntu's
packages from [packages.sury.org](https://packages.sury.org/php/):

```bash
sudo apt-get install -y php8.5-cli php8.5-apcu php8.5-bcmath php8.5-curl php8.5-gd php8.5-igbinary php8.5-imagick php8.5-intl php8.5-mbstring php8.5-mcrypt php8.5-memcache php8.5-memcached php8.5-msgpack php8.5-mysql php8.5-pgsql php8.5-readline php8.5-redis php8.5-soap php8.5-sqlite3 php8.5-xml php8.5-zip
```

```bash
rustup toolchain install 1.100.1 --component rustfmt,clippy && rustup override set 1.100.1
```

```bash
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && NPHP_REQUIRE_PHP=1 cargo test
```

Two things still differ from the image, because nphp copies the official
build: Ubuntu's PHP links the system PCRE2 (the image has the copy
php-src bundles, as nphp does), and its paths are under `/usr` instead of
`/usr/local` (`PHP_BINARY`, `PEAR_INSTALL_DIR`, the default
`include_path`). A test about either may fail on the host and pass in the
image; the image is right.

## `nphp run`

```bash
cargo run -q -p nphp_cli -- run hello.php
```

runs a PHP file, like `php hello.php`: it parses the file, compiles it to
bytecode and runs it (see [07-compiler-and-vm.md](07-compiler-and-vm.md)).
Output, warnings, errors and the exit code are PHP's. Parse errors and
compile errors are reported in PHP's format, with exit code 255.

The compiler doesn't cover the whole language yet (Epic 4 adds it slice
by slice). Code it can't compile stops before running, with **exit code
3** and a message on standard error:

```
nphp: not supported yet: the Foreach statement in /path/hello.php on line 3
```

PHP itself never exits with 3, so the test tools can tell "not supported
yet" apart from "wrong output".

`nphp run` accepts php's `-n` and `-d name=value` options, so the test
tools can pass the same settings to both engines. It follows `precision`,
`serialize_precision`, `error_reporting`, `display_errors` and
`fatal_error_backtraces`, and ignores the others for now. Arguments after
the script belong to the script, as with `php`.

## Differential tests

Every `.php` file under `tests/differential_run/` is run with real PHP and
with `nphp run`. Standard output, standard error and the exit code must be
byte-for-byte identical. **A new test is a new `.php` file in that folder**
(any depth): no registration, no expected-output file. Files a test
includes use another extension, such as `.inc`, so they aren't run on
their own. Real PHP produces
the expected output.

```bash
cargo test -p nphp_cli --test differential_run_test
```

```bash
NPHP_RUN_FILTER=echo cargo test -p nphp_cli --test differential_run_test
```

runs only the scripts whose path contains `echo`. Each script runs from its
own folder, with php-src's test settings (errors shown on standard output,
`-n` so no local `php.ini` is read). Every PHP 8.5+ binary on `PATH` is
compared. Without one the test is skipped, unless `NPHP_REQUIRE_PHP=1` is
set, as in CI.

A difference is shown like this:

```
echo_math.php (vs php8.5):
  nphp doesn't support this yet: nphp: not supported yet: this expression in ... on line 1
  exit code: php Some(0), nphp Some(3)
  stdout:
    php:  "x2"
    nphp: "x"
```

Add a script for each new behavior you make work. A script that doesn't
pass yet can't be committed, as it would fail CI; for work in progress, use
`NPHP_RUN_FILTER` locally.

## php-src tests

php-src's own tests are `.phpt` files. Each has the program (`--FILE--`)
and its expected output (`--EXPECT--`, or `--EXPECTF--` with placeholders
like `%s` and `%d`). Download them as described in
[01-how-to-start.md](01-how-to-start.md#6-optional-the-real-world-corpus),
including `tests/lang`:

```bash
git -C corpus/php-src sparse-checkout set Zend/tests tests/lang ext/standard/tests ext/pcre/tests ext/json/tests ext/ctype/tests ext/hash/tests ext/random/tests ext/filter/tests ext/uri/tests ext/spl/tests ext/date/tests
```

Then:

```bash
cargo build --release
```

```bash
python3 -I tools/compare_phpt.py --run --php php8.5 --root corpus/php-src --folders --pass-list tests/phpt_pass_list.txt corpus/php-src/Zend/tests corpus/php-src/tests/lang corpus/php-src/ext/*/tests
```

Each test runs the way php-src's `run-tests.php` runs it. It is run from
the php-src root with the same INI defaults, plus its `--INI--`, `--ENV--`,
`--STDIN--` and `--ARGS--`. Standard error is merged into standard output.
`--SKIPIF--` and `--CLEAN--` are run with real PHP, because nphp can't run
them yet. When the reference PHP ships an extension nphp builds in (ctype,
mbstring, ...) as a shared module, which `php -n` leaves out, the tool
loads it with `-d extension=` for those runs, as the Rust differential
tests do.

For each failing test, `--report` writes where nphp's output first leaves
what PHP expects: the expected line and nphp's line there, then the start
of nphp's output. `tools/categorize_phpt_failures.py` reads such a report
and puts every failure into a named category (a crash, a missing built-in,
"not supported yet", a parse or compile error message, a missing warning,
destructor timing, ...). [zend_test_failures.md](zend_test_failures.md) is
its result for `Zend/tests`; regenerate it after a full run:

```bash
python3 -I tools/categorize_phpt_failures.py target/phpt_report.txt --prefix Zend/tests/ --title "Zend/tests failures by cause" --output dev-docs/zend_test_failures.md
```

Each test program may run for at most 60 seconds and use at most 512 MB
of memory (address space, set with `setrlimit` on Linux and macOS). Some
php-src tests allocate until PHP stops them at its `memory_limit`; nphp
enforces the same limit (128M, from the runner's settings) and stops
itself first, so the cap is only a safety net: a test that hits it (nphp
needs more memory than PHP for the same data) stops and fails.

To change the memory cap, copy `.env.example` to `.env` (git ignores it)
and set `NPHP_TEST_MEMORY_LIMIT`, written like PHP's `memory_limit`:
`512M`, `1G`, a number of bytes, or `-1` for no limit. The same variable
set in the environment wins over `.env`, which is how CI could change it:

```bash
NPHP_TEST_MEMORY_LIMIT=1G python3 -I tools/compare_phpt.py --run ...
```

Each test ends up as one of:

| Result | Meaning |
|---|---|
| PASS | the output matches |
| UNSUPPORTED | nphp stopped with "not supported yet" |
| FAIL | the output is wrong |
| SKIP | the test can't run here: its `--SKIPIF--` says so, it needs an extension that isn't loaded, or it needs a web server or a debugger |

`--folders` prints the pass rate of every test folder, which shows what to
work on next. `--report FILE` writes every non-passing test with the start
of its output.

### The pass list

`tests/phpt_pass_list.txt` lists the tests that pass today. With
`--pass-list`, the tool exits with 1 when any of them doesn't pass, so
progress never slips backwards. When more tests pass, the tool says so.
Add them with:

```bash
tools/run_in_docker.sh python3 -I tools/compare_phpt.py --run --php php --root corpus/php-src --pass-list tests/phpt_pass_list.txt --update-pass-list corpus/php-src/Zend/tests corpus/php-src/tests/lang corpus/php-src/ext/*/tests
```

(run in the test environment image, so the list matches CI) and commit the updated list with the change that made them pass. Check
the diff: the list should only grow. A test that passes only sometimes
doesn't belong in the list: note it in
[flaky_tests.md](flaky_tests.md) instead.

php-src's `ext/pdo_mysql` and `ext/pdo_pgsql` tests need a server, so
they have their own list, `tests/phpt_server_pass_list.txt`, checked by
CI's database job against MySQL 8.4 and PostgreSQL 18. Run them one at a
time (they share the server's tables), with the servers in the variables
of php-src's `config.inc` files:

```bash
export PDO_MYSQL_TEST_DSN='mysql:host=127.0.0.1;port=3306;dbname=phptest' PDO_MYSQL_TEST_USER=nphp PDO_MYSQL_TEST_PASS=nphp \
    PDO_MYSQL_TEST_HOST=127.0.0.1 PDO_MYSQL_TEST_PORT=3306 PDO_MYSQL_TEST_DB=phptest \
    PDO_PGSQL_TEST_DSN='pgsql:host=127.0.0.1 port=5432 dbname=phptest user=nphp password=nphp'
python3 -I tools/compare_phpt.py --run --php php --root corpus/php-src --jobs 1 --pass-list tests/phpt_server_pass_list.txt corpus/php-src/ext/pdo_mysql/tests corpus/php-src/ext/pdo_pgsql/tests
```

Leave out tests that pass only with a server set up in a particular way
(`ext/pdo_mysql/tests/bug76815.phpt` needs the `SUPER` privilege).

### Checking the runner itself

```bash
python3 -I tools/compare_phpt.py --run --engine php --php php8.5 --root corpus/php-src corpus/php-src/Zend/tests corpus/php-src/tests/lang corpus/php-src/ext/*/tests
```

runs the same tests with real PHP. On PHP 8.5.13, 5,545 of the 5,553 tests
that run pass. The other 8 test fixes that are on php-src's `PHP-8.5`
branch but not yet in that release. A test that fails with real PHP is a
problem with the runner or the PHP build, not with nphp.

### Parse mode

Without `--run`, the tool compares only parsing: `php -l` and `nphp check`
must agree on whether each test's program is valid. See
[00-overview.md](00-overview.md#real-world-corpus).

## In CI

[`.github/workflows/ci.yml`](../.github/workflows/ci.yml):

The jobs below run in the [test environment image](#the-test-environment-image),
built from `docker/Dockerfile` and cached between runs:

- the **Rust tests** job runs `cargo test` with PHP 8.5 and
  `NPHP_REQUIRE_PHP=1`, which includes the differential tests, then
  `tools/compare_phpt_test.py`, the tests of the shards below;
- the **Real-world corpus** job checks that WordPress and Laravel parse,
  builds nphp and downloads php-src's tests (the folders in
  `PHP_SRC_TEST_DIRS` at the top of `ci.yml`, where a new extension's
  test folder goes),
  and splits them into shards of at most 3,000 tests, all of about the
  same size (`compare_phpt.py --list-shards`);
- one **php-src tests N** job per shard, all at the same time, runs its
  tests with nphp (`compare_phpt.py --shard-index N`) and fails if a test
  of the shard in the pass list no longer passes, also from saved and
  loaded units. New tests add shards by themselves: 10,276 tests make 4
  shards of about 2,570, and a 5th comes past 12,000. Each job spends
  about a minute loading the image before its tests, so smaller shards
  cost more runner time than they save: four take 1.5 to 3.5 minutes
  each, and the whole CI run about 5 minutes;
- the **php-src tests summary** job writes the pass rate per folder of
  all the shards to the job summary, and keeps every result that isn't a
  pass as the `phpt-results` artifact.

To run one shard locally, the same way CI does (shard 1: the second
group of tests in name order):

```bash
tools/run_in_docker.sh python3 -I tools/compare_phpt.py --run --php php --root corpus/php-src --pass-list tests/phpt_pass_list.txt --shard-index 1 corpus/php-src/Zend/tests corpus/php-src/tests/lang corpus/php-src/ext/standard/tests corpus/php-src/ext/pcre/tests corpus/php-src/ext/json/tests corpus/php-src/ext/ctype/tests corpus/php-src/ext/hash/tests corpus/php-src/ext/random/tests corpus/php-src/ext/filter/tests corpus/php-src/ext/uri/tests corpus/php-src/ext/spl/tests corpus/php-src/ext/date/tests
```

A shard's job log names its first and last test. Shards follow the test
names, so a test added in one folder can move a few tests to the next
shard; the failing test's name is in the log.

## Current numbers

December 2026, after Epic 4's slices 1 to 5 (expressions, `echo`,
variables, control flow, functions, arrays and `foreach`, string
interpolation, `include` and namespaces): 425 of the 5,553 php-src tests
that run pass, 4,581 use something not supported yet, 547 fail and 179
are skipped.
Most failures need standard library functions (roadmap step 3), or expect
a compile-time error, or a parse error worded exactly as PHP words it.
