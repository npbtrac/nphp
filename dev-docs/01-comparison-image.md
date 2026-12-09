# The comparison image

Epic 12 (#79) compares nphp with PHP 8.5.13, with no OPcache, on Script
1, in both of nphp's modes: time and memory (the rules are in the
[overview](00-overview.md)). The numbers that count come from one Docker
image, so anyone gets the same comparison with one command.

## What is in the repository

| File | What it is |
|---|---|
| `comparison/script1/loop_sum.php` | Script 1: ten million `rand(1, 10)` added up, then printed |
| `comparison/script2/index.php`, `view.php` | Script 2: `index.php` adds two `rand(1, 100)` and echoes `include('view.php')`, which prints `<strong> Value is <sum>`; PHP then prints `1`, what `include` returns |
| `docker/Dockerfile` | the image |
| `comparison/check_image.sh` | checks the image: the versions, and that PHP gives right answers |

The scripts are exactly as epic 12 writes them. Don't
change them: every number measured would change with them.

## What is in the image

Every version is pinned, so a later run compares the same things:

| | Version | Pinned by |
|---|---|---|
| PHP | 8.5.13 (the official `php:8.5.13-cli-trixie` image) | its digest |
| Rust (to build nphp) | 1.99.1, the version of `rust-toolchain.toml`, with rustup 1.29.3 | version, and rustup's SHA-256 |
| Apache | 2.4.71-1~deb13u1 | version, from Debian trixie on 2026-12-08 |
| nginx | 1.26.3-3+deb13u10 | version, from Debian trixie on 2026-12-08 |
| C build tools | build-essential 12.12 | version, from Debian trixie on 2026-12-08 |

The Debian packages come from `snapshot.debian.org`, which keeps every
day's archive, so the pinned versions stay installable after Debian moves
on. Security updates published after that date are not in the image: it
is for measuring, not for serving the internet.

PHP runs as `php -n`: no `php.ini`, so OPcache is off for the command line
and the JIT is disabled (`check_image.sh` checks both).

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
ok: php -n loop_sum.php: 55009576
ok: php -n index.php: <strong> Value is 531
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
compiler mode:
  round 1: php 0.309 s 16904 KiB, nphp 0.045 s 28 KiB: won
  ...
  rounds won: 5 of 5 (at least 4)
  average time: 0.043 s against 0.306 s, 14.1% (at most 50%)
  average memory: 29 KiB against 16914 KiB, 0.2% (at most 25%)
```

To change a pinned version, change it in `docker/Dockerfile` and in
`check_image.sh` in a commit of its own, and measure again.
