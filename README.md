# nphp

[![CI](https://github.com/npbtrac/nphp/actions/workflows/ci.yml/badge.svg)](https://github.com/npbtrac/nphp/actions/workflows/ci.yml)

A new, very simple PHP engine written in Rust, built from nothing. For now
it runs **what its [list](dev-docs/00-overview.md#what-nphp-understands)
says and nothing else**, and aims to run it fast from the first day, in two
modes:

- **interpreter mode** reads a script and runs it, as `php` does, in at
  most 80% of PHP 8.5.13's time (with no OPcache);
- **compiler mode** turns a script into a machine code program, which must
  run in at most 50% of PHP's time;
- and both use at most 25% of PHP's memory;
- `comparison/script-overall.php`, some of everything nphp runs, takes
  at most 50% of PHP's time and 20% of its memory in interpreter mode,
  25% and 10% in compiler mode.

Choose interpreter mode to run PHP as flexibly as `php` does: a changed
file or setting shows at once. Choose compiler mode for the most speed and
the least memory, with its trade-offs: the site's PHP files and settings
are fixed when the program is compiled, and changing one means compiling
again; what describes the place and the moment it runs (its folder, the
environment, the clock, the request) is read when it runs. The
[overview](dev-docs/00-overview.md#which-mode-to-choose) lists every
trade-off. In both modes nphp must be faster than PHP and hold less
memory, and memory matters most: holding far less of it is what nphp is
written in Rust for.

From the author:
I'm a veteran PHP who started working with it since the version 3 (I didn't
notice about the version at that time). So far on Dec 2026, I have seen
that PHP faced several big problems. But I still want to work with PHP.
So, I maybe a dreamer because I have never worked on the compilers, but with
the help from AI tools, I started this project to "Make PHP great again"
(I apologize president Trump for using this quote without his green-light).

## Status (December 2026)

nphp is starting fresh (epic 12, #79). The first engine, which ran
WordPress 7 and Laravel 13 unmodified, is kept on the
[`legacy/main`](https://github.com/npbtrac/nphp/tree/legacy/main) branch.

Both modes of the new `nphp` work. The
[overview](dev-docs/00-overview.md) has the complete list of what nphp
understands, the speed targets and the roadmap.

## Getting started

nphp is linked statically on Linux x86-64, which needs glibc's static
library (`libc6-dev`, part of `build-essential` on Debian and Ubuntu).

```sh
cargo build --release
target/release/nphp comparison/script-overall.php    # interpreter mode
target/release/nphp comparison/script-web.php
```

Compiler mode writes a program for Linux on x86-64 that runs with no nphp
and no PHP installed:

```sh
target/release/nphp compile comparison/script-overall.php -o script-overall
./script-overall
```

Both modes also serve a folder's scripts over HTTP, or over FastCGI for
Apache and nginx:

```sh
target/release/nphp serve comparison --http 8080    # interpreter mode
target/release/nphp compile comparison/script-web.php -o index
./index --fastcgi 9000                                        # compiler mode
```

## Documentation

- [Overview](dev-docs/00-overview.md): what nphp runs, its two modes, the
  targets, the roadmap and how the code is organized. Start here.
- [The comparison image](dev-docs/01-comparison-image.md): the two
  scripts, and the Docker image with PHP 8.5.13, Apache and nginx at
  pinned versions.
- [Contributing](CONTRIBUTING.md): the rules for changes and pull requests.

## License

nphp is licensed under the [BSD 3-Clause License](LICENSE). PHP's own license
is BSD-3-Clause plus a few terms specific to the PHP Group, and the
[PHP License Update RFC](https://wiki.php.net/rfc/php_license_update) proposes
moving PHP 9 to plain BSD-3-Clause.
