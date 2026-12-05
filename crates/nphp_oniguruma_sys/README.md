# nphp_oniguruma_sys

Oniguruma 6.9.10, the release archive
https://github.com/kkos/oniguruma/releases/download/v6.9.10/onig-6.9.10.tar.gz
(SHA-256
`2a5cfc5ae259e4e97f86b68dfffc152cdaffe94e2060b770cb827238d769fc05`, the
digest of the `onig-6.9.10.tar.gz.sha256` file published with the
release), built statically by `build.rs` for mbstring's `mb_ereg*()`
functions. PHP 8.5 links the system's Oniguruma; 6.9.10 is the release the
reference PHP links.

`oniguruma/` holds the C files and headers of the release's `src/` that
`src/Makefile.am` builds into `libonig` (without the POSIX API), the data
files `unicode.c` includes, and the licence (`oniguruma/COPYING`), all
unchanged. `oniguruma/config.h` is written by hand in place of the one
`configure` makes, so the build runs no autotools and works on glibc and
musl alike.

To update Oniguruma, replace the files of `oniguruma/` (except
`config.h`) with those of a newer release, check `src/Makefile.am` for
new source files, and change the version here, in `Cargo.toml` and in
`oniguruma/config.h`.
