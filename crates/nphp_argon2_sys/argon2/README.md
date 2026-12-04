# libargon2 20190702

These are files of the libargon2 20190702 release, unchanged: the public
header (`include/argon2.h`), the portable reference code in `src/` (the
SSE `opt.c` and the command-line tools, tests and benchmarks are left
out) and `LICENSE`.

- source: <https://github.com/P-H-C/phc-winner-argon2/archive/20190702.tar.gz>
  (the release's tag, `20190702`)
- size: 1,505,307 bytes
- SHA-512: `0a4cb89e8e63399f7df069e2862ccd05308b7652bf4ab74372842f66bcc60776399e0eaf979a7b7e31436b5e6913fe5b0a6949549d8c82ebd06e0629b106e85f`.
  The project publishes no checksum of its own; this is the one Alpine
  Linux's `argon2` package checks the same file against
  (`main/argon2/APKBUILD` in <https://gitlab.alpinelinux.org/alpine/aports>).

libargon2 is under the Creative Commons CC0 1.0 waiver or the Apache
License 2.0, at your option (`LICENSE`).

To update, download a newer release from
<https://github.com/P-H-C/phc-winner-argon2/releases>, check it against a
published checksum, replace these files, and change the release here, in
`../Cargo.toml` and in `../src/lib.rs` (and the symbol list in
`../build.rs` if the library exports new ones).
