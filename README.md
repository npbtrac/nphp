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

nphp can parse all of PHP 8.5 today, and a test harness compares
everything it runs with real PHP. It is now learning to run PHP code:
expressions, variables, control flow, functions, arrays and string
interpolation work, and `include`, namespaces, classes and the rest of
the language come next. See the
[roadmap](dev-docs/00-overview.md#roadmap-to-the-first-goal).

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
- [Contributing](CONTRIBUTING.md): the rules for changes and pull requests.


## License

nphp is licensed under the [BSD 3-Clause License](LICENSE). PHP's own license
is BSD-3-Clause plus a few terms specific to the PHP Group, and the
[PHP License Update RFC](https://wiki.php.net/rfc/php_license_update) proposes
moving PHP 9 to plain BSD-3-Clause.
