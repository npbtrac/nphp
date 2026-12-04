# nphp_libgd_sys

The copy of libgd that PHP 8.5.13 bundles: `ext/gd/libgd/` of
https://www.php.net/distributions/php-8.5.13.tar.xz (SHA-256
`607602acaf0c3061818e9916ec44a058e8b3d43959a83862b9cd3ec7bf5b785f`, the
digest php.net publishes), built statically by `build.rs` on the bundled
zlib (`nphp_zlib_sys`), libpng 1.6.59 (`nphp_libpng_sys`), libjpeg-turbo
3.2.1 (`nphp_libjpeg_sys`) and libwebp 1.6.0 (`nphp_libwebp_sys`), for the
gd extension (`nphp_ext_gd`).

## Why php-src's copy and not an upstream libgd release

The latest libgd release is 2.3.3
(https://github.com/libgd/libgd/releases/download/gd-2.3.3/libgd-2.3.3.tar.xz,
September 2021). php-src's copy forked from libgd long ago and has kept
its own fixes since; the two differ in most files (`gd.c`,
`gd_interpolation.c`, `gd_png.c`, `gd_gif_out.c`, `gd_topal.c`,
`gd_filter.c`, `gd_crop.c`, `gd_rotate.c`, ...). nphp builds php-src's copy
because PHP's behaviour is defined by it:

- the official PHP builds (the `php` Docker images CI uses, Windows
  builds, `./configure --enable-gd`) use the bundled copy unless told to
  use a system libgd, and report `GD_BUNDLED` 1 and the GD version
  "bundled (2.1.0 compatible)";
- php-src's own tests (`ext/gd/tests`) are written for it: many check
  pixels, palettes, warnings and the encoded bytes it gives, and skip
  themselves on a system libgd;
- PHP's `gd.c` uses what only the bundled copy has: `gdImagePngCtxEx()`
  with its filter argument (`imagepng()`'s `$filters`), and "fallible"
  allocation for pixel rows, which returns null at `memory_limit` so
  libgd frees what it made before PHP's "Allowed memory size" error
  ends the script.

A PHP built against upstream libgd 2.3.3 (Ubuntu's and Debian's distro
packages do this) gives different bytes for some formats (GIF quantizing,
for instance) and different messages; nphp follows the bundled copy.

## What is vendored

`libgd/` holds the C files that php-src's `config.m4` compiles for the
bundled copy (its `extra_sources`), less `gd_avif.c`, `gdft.c`,
`gdkanji.c` and `gdxpm.c` (AVIF, FreeType, JIS fonts and XPM, which nphp
builds without), and every header of the copy except `jisx0208.h`,
unchanged. php-src ships no licence file inside `ext/gd/libgd`:
`libgd/COPYING` is libgd's licence from the libgd 2.3.3 release, which
covers the copy, and `libgd/PHP-LICENSE` is PHP's licence (php-src's
`LICENSE`), which covers `gd_xbm.c`, a PHP Group file.

The copy includes `php.h` and `php_compat.h` from php-src: `shim/` holds
nphp's own small replacements. `php.h` sends `emalloc()`, `efree()`,
`safe_emalloc()` and the "fallible" `femalloc()` to Rust functions
(`src/lib.rs`) that allocate with Rust's global allocator, so gd's
images count towards `memory_limit` as in PHP, and gives `vspprintf()`.
`php_compat.h` doesn't rename the symbols (php-src does, to live beside a
system libgd; nphp links no other libgd). `glue/nphp_gd_glue.c` is nphp's
C glue: libgd's error method (formatting its printf-style messages for
the gd function to report), and reading an XBM file from memory
(`gdImageCreateFromXbm()` only takes a `FILE*`).

To update, replace the files of `libgd/` with those of a newer PHP
release's `ext/gd/libgd`, check that the copy still needs only what
`shim/php.h` gives, compare `config.m4`'s source list with `build.rs`, and
change the version here, in `Cargo.toml` and in `src/lib.rs`.
