# The comparison image

Epic 12 (#79) compares nphp with PHP 8.5.13, with no OPcache, in
both of nphp's modes: time and memory (the rules are in the
[overview](00-overview.md)). The numbers that count come from one Docker
image, so anyone gets the same comparison with one command.

## What is in the repository

| File | What it is |
|---|---|
| `comparison/script-epic-12.php` | everything epic 12 built but `include`, in 1,000,000 turns |
| `comparison/script-epic-12-include.php`, `parts-epic-12-include/` | 100 files that include each other, each included once; the 60 items declare and call a function each, check `__FILE__` and `__LINE__` and give back a value; blocks and pages use `require`, `include_once` and `require_once` too |
| `comparison/script-epic-13.php` | everything epic 13 built (floats, strings, comparisons, `if`, `while`), in 1,000,000 turns |
| `comparison/script-epic-14.php` | everything epic 14 built (functions, `return`, functions that call themselves), in 1,000,000 turns |
| `comparison/script-epic-15.php` | everything epic 15 built but `include` (names, constants, `eval`, `__FILE__`, `__DIR__`, `__LINE__`), in 1,000,000 turns |
| `comparison/script-epic-16.php` | everything epic 16 built (PHP's messages, `@`, the functions a script sets for them and for the end, settings, the limits on memory and time), in 1,000,000 turns |
| `comparison/script-epic-17.php` | everything epic 17 built (the other operators, ways to give a value, strings, casts and statements), in 1,000,000 turns |
| `comparison/script-epic-18.php` | what epic 18 has built of arrays, in 1,000,000 turns |
| `comparison/script-epic-19.php` | what epic 19 has built of functions (default values, those worked out at the call too, arguments given by name, to functions found by their names too, types, functions declared inside `if`, and references), in 1,000,000 turns |
| `comparison/script-epic-20.php` | what epic 20 built so far (the functions on types, on numbers, and those that print or format), in 1,000,000 turns |
| `comparison/script-epic-21.php` | what epic 21 built so far (the functions that look into an array, and some of those that build or change one), in 1,000,000 turns |
| `comparison/script-epic-34.php` | the 11 functions of the extension `ctype`, in 1,000,000 turns |
| `comparison/parts-epic-N/`, `compare_parts.py` | each part of an epic's script alone, measured against PHP by hand ([08-benchmarks.md](08-benchmarks.md)) |
| `comparison/script-overall.php` | some of what each epic built, in 1,000,000 turns |
| `comparison/script-web.php`, `view.php` | the page for the web servers: it adds two `rand(1, 100)` and echoes `include('view.php')`, which prints `<strong> Value is <sum>`; PHP then prints `1`, what `include` returns |
| `docker/Dockerfile` | the image |
| `comparison/check_image.sh` | checks the image: the versions, and that PHP gives right answers |

What each script has, and the limits, are in the
[overview](00-overview.md#the-targets). Changing a script changes every
number measured with it: measure again, and say so.

## What is in the image

Every version is pinned, so a later run compares the same things:

| | Version | Pinned by |
|---|---|---|
| PHP | 8.5.13 (the official `php:8.5.13-cli-trixie` image) | its digest |
| PHP-FPM | 8.5.13, the `php-fpm` program of the official `php:8.5.13-fpm-trixie` image | its digest |
| Rust (to build nphp) | 1.99.1, the version of `rust-toolchain.toml`, with rustup 1.29.3 | version, and rustup's SHA-256 |
| Apache | 2.4.71-1~deb13u1 | version, from Debian trixie on 2026-12-08 |
| nginx | 1.26.3-3+deb13u10 | version, from Debian trixie on 2026-12-08 |
| C build tools | build-essential 12.12 | version, from Debian trixie on 2026-12-08 |

The Debian packages come from `snapshot.debian.org`, which keeps every
day's archive, so the pinned versions stay installable after Debian moves
on. Security updates published after that date are not in the image: it
is for measuring, not for serving the internet.

PHP runs as `php -n`: no `php.ini`, so OPcache is off for the command line
and the JIT is disabled (`check_image.sh` checks both). PHP-FPM runs as
`php-fpm -n` too, with the configuration the test writes. It is the
reference behind nginx and Apache for `script-web.php`; the fpm image is built
from the same PHP source, on the same Debian, as the CLI image, and only
its `php-fpm` program is copied in, so what the scripts are timed against
doesn't change.

## Using it

Build it and check it:

```bash
docker build -t nphp-comparison docker
docker run --rm -v "$PWD:/work" nphp-comparison sh comparison/check_image.sh
```

The second command prints one `ok:` line per check, for example:

```text
ok: PHP: 8.5.13
ok: php -n's OPcache and JIT: false jit=disable
ok: PHP-FPM: PHP 8.5.13 (fpm-fcgi)
ok: php -n script-epic-12.php: 1000000
ok: php -n script-epic-12-include.php: 100
ok: php -n script-epic-13.php: 1000000
ok: php -n script-epic-14.php: 1000000
ok: php -n script-epic-15.php: 1000000
ok: php -n script-epic-16.php: 1000000
ok: php -n script-epic-17.php: 1000000
ok: php -n script-epic-18.php: 1000000
ok: php -n script-epic-20.php: 1000000
ok: php -n script-overall.php: 1000000
ok: php -n script-web.php: <strong> Value is 531
```

CI runs the same two commands when a pull request changes `docker/`,
`comparison/` or the workflow (`.github/workflows/comparison-image.yml`).
It times nothing: the comparison of PHP and nphp, in both of nphp's modes,
is story 8's test, which CI's comparison job runs in the same image on
every pull request. By hand:

```bash
docker run --rm --cap-add SYS_PTRACE -v "$PWD:/work" nphp-comparison \
    cargo test --release --test php_comparison_test -- --ignored --nocapture
```

It prints each round and the averages, for example:

```text
script-epic-12.php, only numbers and loops:
  round 1: php 985.39 ms 16920 KiB, interpreter mode 390.78 ms 2788 KiB, compiler mode 99.83 ms 208 KiB
  ...
  compiler mode, average time: 98.83 ms against 994.38 ms, 9.9% (at most 50%): met
  compiler mode, average memory: 209.33 KiB against 16953.33 KiB, 1.2% (at most 25%): met
```

CI's web-servers job checks `script-web.php` behind nginx and Apache in the same
image, as the runner's user (so the three servers run as they do on a
developer's machine):

```bash
docker run --rm --user "$(id -u):$(id -g)" -v "$PWD:/work" nphp-comparison \
    cargo test --release --test web_server_comparison_test -- --ignored --nocapture
```

It prints one line per nphp route, for example:

```text
PHP 8.5.13 (fpm-fcgi) (built: Nov 20 2026 15:02:28) (NTS)
ok: nginx to nphp serve over FastCGI (script2): 18 of 18 answers are PHP's
...
ok: Apache to compiled nphp over HTTP (script2-fixed-sum): 18 of 18 answers are PHP's
```

What it compares is in the [overview](00-overview.md#the-same-answers-as-php-behind-nginx-and-apache).

To change a pinned version, change it in `docker/Dockerfile` and in
`check_image.sh` in a commit of its own, and measure again.
