# nphp

[![CI](https://github.com/npbtrac/nphp/actions/workflows/ci.yml/badge.svg)](https://github.com/npbtrac/nphp/actions/workflows/ci.yml)

A PHP engine written in Rust. It supports **PHP 8.5 and newer** (8.4 and
older are not supported) and aims to run real applications **unmodified**,
faster than the official PHP.

From the author:
I'm a veteran PHP who started working with it since the version 3 (I didn't
notice about the version at that time). So far on Dec 2026, I have seen 
that PHP faced several big problems. But I still want to work with PHP. 
So, I maybe a dreamer because I have never worked on the compilers, but with
the help from AI tools, I started this project to "Make PHP great again" 
(I apologize president Trump for using this quote without his green-light).

**First goal:**
**WordPress 7+** and **Laravel 13+** work correctly behind a web server, on
PHP 8.5+. (Dec 2026)

## Supported versions

There is no backward compatibility: older versions are not supported.

| | Supported | Pinned for testing |
|---|---|---|
| PHP | 8.5 and newer (8.4 and older are not supported) | PHP 8.5 |
| WordPress | 7 and newer | 7.1.5 |
| Laravel | 13 and newer | `laravel/framework` v13.44.1 |

## Status (December 2026)

WordPress 7 and Laravel 13 run on nphp, unmodified, from the command line
and behind a web server:

- both acceptance checklists ([Laravel](dev-docs/02-laravel-acceptance.md),
  [WordPress](dev-docs/03-wordpress-acceptance.md)) pass on nphp as on
  PHP 8.5, on `nphp fpm` behind nginx, on `nphp serve` and from the
  command line (`artisan`, `wp-cron.php`);
- WordPress's, Laravel's and PHPUnit's own test suites give the same
  results under nphp as under PHP 8.5, apart from the few tests the
  checklists' pages list (they need pcntl, Imagick or AVIF images, which
  nphp doesn't have);
- 30 minutes of mixed load on each app ends with zero errors and flat
  memory, and long-running scripts (queue workers, long PHPUnit runs)
  keep their memory flat;
- nphp is still 3 to 10 times slower than PHP with OPcache: pages are
  usable, and speed is the next part of the
  [roadmap](dev-docs/00-overview.md#roadmap-to-the-first-goal).

Shared hosting from a compiled bundle (#20) is the last part of the first
goal.

## Getting started

```sh
cargo build --release
target/release/nphp artisan about                         # a Laravel app's console
target/release/nphp fpm --listen 127.0.0.1:9000           # in place of php-fpm, behind nginx
target/release/nphp serve --root /var/www/wordpress       # or on its own
```

[Serving an app](dev-docs/11-serving-an-app.md) walks through each setup,
with the nginx configurations, and has the measured results.

## Documentation

- [Overview](dev-docs/00-overview.md): the design, the pinned targets and
  the roadmap. Start here.
- [How to start](dev-docs/01-how-to-start.md): build nphp, run the tests
  and find your way around the code.
- What "works" means: the [Laravel](dev-docs/02-laravel-acceptance.md) and
  [WordPress](dev-docs/03-wordpress-acceptance.md) acceptance checklists.
- [The reference setup](dev-docs/04-reference-setup.md): WordPress and
  Laravel on real PHP 8.5, which nphp is compared with.
- [The test harness](dev-docs/05-test-harness.md): how every program nphp
  runs is compared with real PHP.
- [The runtime](dev-docs/06-runtime.md): how PHP values, strings, arrays,
  objects and references are stored, converted and compared.
- [The compiler and the VM](dev-docs/07-compiler-and-vm.md): how PHP code
  is turned into bytecode and run.
- [The standard library](dev-docs/08-standard-library.md): the built-in
  functions and extensions, and the C libraries nphp builds.
- [PHPUnit's own suite](dev-docs/09-phpunit-suite.md) under nphp and PHP.
- [The web server](dev-docs/10-web-server.md): `nphp fpm`, `nphp-cgi`,
  `nphp serve`, their limits and operations, and the soak and speed runs.
- [Serving an app](dev-docs/11-serving-an-app.md): WordPress and Laravel on
  nphp, step by step.
- [Contributing](CONTRIBUTING.md): the rules for changes and pull requests.


## License

nphp is licensed under the [BSD 3-Clause License](LICENSE). PHP's own license
is BSD-3-Clause plus a few terms specific to the PHP Group, and the
[PHP License Update RFC](https://wiki.php.net/rfc/php_license_update) proposes
moving PHP 9 to plain BSD-3-Clause.
