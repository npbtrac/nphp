# PHP's own tests

From epic 17 (#127) on, PHP's own tests say how much of PHP nphp
matches. They are the `.phpt` files of php-src at the tag of PHP 8.5.13,
run with PHP 8.5.13 and with nphp in both modes. Every later epic makes
the list of the tests that pass longer.

## The tests

The core's test folders at the tag `php-8.5.13` (commit
`46bcb661df53d9ded93fef239e15707bf7cea2e9`): `Zend/tests`, `tests`, and
the `tests` folders of `ext/standard`, `ext/spl`, `ext/reflection`,
`ext/pcre`, `ext/date`, `ext/json`, `ext/hash`, `ext/random`, `ext/uri`
and `ext/opcache`: 14,029 tests, and since epic 34 `ext/ctype`: 14,078.

They are not kept in the repository.
[`comparison/php_tests/fetch_php_tests.sh`](../comparison/php_tests/fetch_php_tests.sh)
fetches them into `target/php-tests/php-8.5.13`, from a php-src clone
when it is given one (nothing is downloaded then), else the tag's commit
from GitHub. It checks that the tag is the pinned commit and that the
files are the pinned checksum (a SHA-256 of every file's SHA-256 and
path):

```bash
sh comparison/php_tests/fetch_php_tests.sh [php-src clone]
```

The tests of nphp's extensions come beside them:
[`comparison/php_tests/extension_tests.txt`](../comparison/php_tests/extension_tests.txt)
names each extension whose `ext/<name>/tests` is fetched and run, with the
checksum of its tests (`ctype` is the first). An epic that adds an extension adds its line; the core's tests
and their checksum stay as they are.

CI fetches them once on its runner and keeps them in its cache until the
script or that list changes; the comparison image, where they run, reads them from
the repository's folder.

## The four outcomes

Every test ends as one of four:

| Outcome | When |
|---|---|
| **passes** | PHP 8.5.13 passes it, and nphp does in both modes |
| **differs** | PHP passes it, and nphp prints something else in a mode, or runs past the time limit, or crashes |
| **refused** | PHP passes it, and nphp says `not supported` in a mode: a part of PHP it doesn't have yet, a value of a setting it can't change yet, or arguments to a script (`--ARGS--`) |
| **left out** | PHP itself skips it (its `--SKIPIF--`, or an extension `php -n` doesn't have) or fails it; PHP's runner expects it to fail or calls it flaky (`--XFAIL--`, `--FLAKY--`); or it needs what PHP's command line doesn't run: a web request (`--GET--`, `--POST--` and the other sections of php-cgi), phpdbg, or other tests (`--REDIRECTTEST--`) |

A run of nphp that hangs or crashes doesn't stop the run: the test
differs, and the run lists it as a finding for the rule that no script
can crash or hang nphp.

## How a test runs

The runner ([`crates/nphp/tests/php_tests/test_runner.rs`](../crates/nphp/tests/php_tests/test_runner.rs))
does what PHP's own runner (`run-tests.php` of PHP 8.5.13) does:

- it reads the test as `run-tests.php` reads it, with the sections it
  knows (`--FILE--`, `--FILEEOF--`, `--FILE_EXTERNAL--`, `--EXPECT--`,
  `--EXPECTF--`, `--EXPECTREGEX--` and their `_EXTERNAL` forms, `--INI--`,
  `--SKIPIF--`, `--ARGS--`, `--ENV--`, `--STDIN--`, `--GET--`, `--POST--`,
  `--CLEAN--`, `--CAPTURE_STDIO--` and the others), and leaves out a test
  it refuses;
- it writes the script beside the test (`foo.phpt` gives `foo.php`) and
  runs it with `php -n`, the settings `run-tests.php` gives every test
  (`display_errors=1`, `error_reporting=E_ALL`, `precision=14`,
  `memory_limit=128M` and the others), then the test's `--INI--`, its
  `--ENV--` and its `--STDIN--`, from the folder of the tests, the output
  and the errors in one stream;
- `--SKIPIF--` and `--CLEAN--` run with PHP, `--CLEAN--` after every run
  (PHP's, then each of nphp's), so each starts as the first did;
- an output is judged as `run-tests.php` judges it: trimmed, then equal
  to `--EXPECT--`, or matching `--EXPECTF--` or `--EXPECTREGEX--` with
  PHP's regular expressions
  ([`comparison/php_tests/match_output.php`](../comparison/php_tests/match_output.php));
- when PHP passes it, nphp runs the script with the same settings and
  environment, then compiles it with them (`nphp compile -n -d ...`, as
  a compiled program has the settings it was compiled with) and runs
  the program, put beside the test. What compiling prints when nphp
  refuses a file before it runs is that mode's output;
- every run of a program has a time limit of 20 seconds. Past it, the
  program and what it started are stopped.

What is not as in `run-tests.php`:

- nphp takes 31 of the 38 settings `run-tests.php` gives every test, and
  runs with PHP's built-in value of the other 7, as it refuses a value
  of a setting it can't change yet: `fatal_error_backtraces=Off`,
  `docref_ext=.html`, `opcache.file_update_protection=0`,
  `opcache.revalidate_freq=0`, `opcache.jit_hot_loop=1`,
  `opcache.protect_memory=1` and `short_open_tag=0`. The runner asks nphp
  which it takes when it starts, so a setting nphp learns is given from
  then on. A test's own `--INI--` is always given, and nphp's refusal
  makes the test refused;
- `--ARGS--` is split at blanks, with no shell;
- `SKIP_ONLINE_TESTS` and `SKIP_SLOW_TESTS` are set, so PHP skips the
  tests that use the network or take long;
- an extension that `php -n` doesn't have built in is not loaded: its
  tests are left out ([what an epic with one
  does](10-extensions.md#7-test-it));
- the tests run on as many threads as the machine has, those with
  `--CONFLICTS--` (or a `CONFLICTS` file in their folder) one by one at
  the end.

## The list of passing tests

[`comparison/php_tests/passing_tests.txt`](../comparison/php_tests/passing_tests.txt)
lists the tests that pass. CI's comparison job runs each of them in the
comparison image, and fails when one stops passing:

```bash
cargo test --release --test php_tests_test -- --ignored --nocapture pass_listed_tests
```

All the tests, on any machine with PHP 8.5.13 (`PHP_BINARY` names another
than the `php` in PATH), in about a minute on 12 threads:

```bash
cargo test --release --test php_tests_test -- --ignored --nocapture run_all_tests
```

Only those of a folder, as an extension's while it is written:

```bash
PHP_TEST_FOLDER=ext/ctype/tests cargo test --release --test php_tests_test -- --ignored --nocapture run_all_tests
```

It writes into `target/php-tests/`:

- `outcomes.txt`: each test's outcome and why;
- `counts.md`: the table below;
- `passing_tests.txt`: the new list, the tests that pass now.

It prints the tests that newly pass and the findings, and fails when a
listed test stopped passing. A pull request that makes more tests pass
copies the new list over `comparison/php_tests/passing_tests.txt` and
the table below.

The runner's own tests (`read_each_section`, `refuse_broken_tests`,
`stop_hanging_nphp`, and with PHP `judge_each_kind_of_test`) use the
small tests in `crates/nphp/tests/php_tests/fixtures`: one of each kind
of section, one that passes, one that differs, one nphp refuses, one PHP
skips and one that never ends.

## The counts

After the fixes of older differences that `var_dump` and `print_r` brought
to light (2026-12-28), which made 5 more of `Zend/tests` pass; five others
are [left as they are](00-overview.md) (an error handler that changes what
the expression is reading or writing). Epic 20, story 1 had made 7 more pass: 3 in
`ext/random/tests`, 2 in `tests/lang`, and one each in `Zend/tests` and
`ext/standard/tests`. Epic 21, story 1 had made 2 more pass. One of `Zend/tests` now runs and counts as different
(`bug66218.phpt`): it looks for `dl`, a function nphp doesn't have yet.
Epic 19, story 4 had made 9 more pass. Several count as different only as
PHP's runner turns `fatal_error_backtraces` off, a setting nphp doesn't
have yet: their messages are PHP's.

| Folder | Tests | PHP passes | nphp passes | Differs | Refused | Left out |
|---|---:|---:|---:|---:|---:|---:|
| `Zend/tests` | 5427 | 5287 | 479 | 241 | 4567 | 140 |
| `tests` | 895 | 757 | 164 | 15 | 578 | 138 |
| `ext/standard/tests` | 3900 | 3208 | 357 | 23 | 2828 | 692 |
| `ext/spl/tests` | 801 | 796 | 0 | 0 | 796 | 5 |
| `ext/reflection/tests` | 540 | 534 | 0 | 0 | 534 | 6 |
| `ext/pcre/tests` | 174 | 166 | 0 | 0 | 166 | 8 |
| `ext/date/tests` | 707 | 692 | 0 | 2 | 690 | 15 |
| `ext/json/tests` | 97 | 95 | 0 | 0 | 95 | 2 |
| `ext/hash/tests` | 85 | 82 | 0 | 0 | 82 | 3 |
| `ext/random/tests` | 70 | 69 | 9 | 0 | 60 | 1 |
| `ext/uri/tests` | 335 | 329 | 0 | 0 | 329 | 6 |
| `ext/opcache/tests` | 998 | 952 | 49 | 5 | 898 | 46 |
| `ext/ctype/tests` | 49 | 48 | 1 | 0 | 47 | 1 |
| **All** | 14078 | 13015 | 1059 | 286 | 11670 | 1063 |

With `var_dump` and `print_r` swapped for a function of the script's own,
89 of PHP's tests that call one of epic 21's functions of story 1 print in
both modes what PHP prints for the same files. The others: 5 print keys
taken at random, 1 has its `declare` out of place then, and nphp refuses
75 for something else in them (`try`, `class`, references and the like).

`ext/ctype/tests` (epic 34, story 3): 49 tests,
PHP passes 48, 1 left out (it needs a German locale). nphp has all of
`ctype`. One passes since `var_dump` came (epic 20, story 2); nphp still
refuses 47, each for something of PHP's core it has not yet: `setlocale`
with its constants (46) and `chr`. They go on the list of passing tests when those come. Until then they were
run by hand with these swapped for functions of the script's own, and
without the lines that make an object or open a file: all 48 print in both
modes what PHP prints for the same files.

"PHP passes" is the tests PHP 8.5.13 passes here: passes, differs and
refused; how many depends on the machine too (its PHP's extensions, its
locales), so the counts of epic 18, taken on another one, had 12,879.
Hangs and crashes of nphp: none.
