# PHPUnit's own test suite

Epic 5 is done when, among other things, PHPUnit runs its own test suite
under nphp with the same results as under `php`. PHPUnit is what Laravel's
and most PHP projects' tests run on, and its suite exercises much of the
engine: reflection (its test doubles are generated from it), error
handlers and their stack traces, output buffering, serialization,
`proc_open()` (its end-to-end `.phpt` tests and tests run in isolation
start `PHP_BINARY`, so under nphp they start nphp), `$_SERVER['argv']`,
ini settings and exit codes.

## Running the comparison

```sh
cargo build --release
tools/run_phpunit_suite.sh
```

The first run clones PHPUnit at the version Laravel 13 uses (12.5.45, see
`corpus/laravel/vendor/composer/installed.json`) into `corpus/phpunit`
and installs its dev dependencies with Composer under `php` (network
needed; set `COMPOSER_COMMAND` when Composer isn't on `PATH`, for example
`php corpus/composer.phar`). Then it runs the whole suite, every test
suite of PHPUnit's `phpunit.xml` (`unit` and `end-to-end`), once with
`php ./phpunit` and once with `target/release/nphp ./phpunit`, each with a
JUnit log (`--log-junit`), and compares the two logs test by test with
`tools/compare_phpunit_results.py`: the counts of each engine, then every
test whose result (pass, failure, error, skipped) differs, with the start
of nphp's message. It exits with 1 when a test differs. The logs and
outputs are in `target/phpunit_suite/`.

nphp reads the `php.ini` the reference PHP reads (the script sets `PHPRC`
and `PHP_INI_SCAN_DIR` from `php`): a distribution's PHP keeps its
`php.ini` elsewhere than the official image's `/usr/local/etc/php`, nphp's
default, and settings such as `zend.assertions` decide which tests skip.

Settings: `PHP_BINARY_PATH` (the reference PHP), `NPHP_BINARY`,
`PHPUNIT_VERSION`, and `PHPUNIT_ARGUMENTS` for more arguments to both
runs (`--testsuite unit`, `--filter ...`). In the test environment image:

```sh
NPHP_BINARY=target/docker/release/nphp tools/run_in_docker.sh tools/run_phpunit_suite.sh
```

The suite takes about two minutes under `php` and somewhat longer under
nphp. It isn't a CI step: it needs the network to install PHPUnit, and
the end-to-end tests that open sockets reach `www.example.com`.

## Results

With PHP 8.5.13, PHPUnit 12.5.45, 5012 tests:

| | pass | failure | error | skipped |
|---|---|---|---|---|
| php | 4987 | 1 | 0 | 24 |
| nphp | 4982 | 3 | 0 | 27 |

`tests/end-to-end/generic/defaulttestsuite-using-testsuite-without-name.phpt`
fails under both engines (PHPUnit's own expectation doesn't match its
behaviour at this version). The tests whose result still differs, and
why:

- `cli/child-process-output.phpt`, `event/risky-time-limit-exceeded.phpt`
  and `regression/2085.phpt` skip under nphp: they need the `pcntl`
  extension, which nphp doesn't have.
- `generic/expect-error-log-with-open_basedir.phpt` and
  `generic/expect-error-log-fail-with-open_basedir.phpt` fail: nphp
  doesn't enforce `open_basedir`.
