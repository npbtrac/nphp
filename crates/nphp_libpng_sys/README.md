# nphp_libpng_sys

libpng 1.6.59, the release archive
https://download.sourceforge.net/libpng/libpng-1.6.59.tar.xz, linked from
http://www.libpng.org/pub/png/libpng.html (SHA-256
`d80dd2a38a37f803cb9b6ac7b14bd6e74ddc3b654780a8380bdf93523fdb4389`, the
digest that page publishes), built statically by `build.rs` on the bundled
zlib (`nphp_zlib_sys`) for the gd extension.

`libpng/` holds the library's C files and headers from the root of the
release, unchanged, and its licence (`libpng/LICENSE`).
`libpng/generated/pnglibconf.h` is the release's
`scripts/pnglibconf.h.prebuilt`, the configuration `configure` makes with
the default options. The hardware-specific filter code (`arm/`, `intel/`,
...) is not vendored and is switched off in `build.rs`.

To update libpng, replace the files of `libpng/` with those of a newer
1.6 release, copy its `scripts/pnglibconf.h.prebuilt` again, and change the
version here, in `Cargo.toml` and in `src/lib.rs`.
