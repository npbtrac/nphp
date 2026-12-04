//! libpng 1.6.59, the release of <http://www.libpng.org/pub/png/libpng.html>
//! (`libpng-1.6.59.tar.xz`, checked against the SHA-256 that page
//! publishes), built by `build.rs` and linked statically on the bundled
//! zlib, so nphp needs no system libpng and works the same on musl. See
//! `README.md`.
//!
//! Only C code uses it (the bundled libgd's `gd_png.c`), through the
//! headers this crate exports (`DEP_NPHP_LIBPNG_INCLUDE`), so no function
//! is declared here.

// libpng calls zlib's deflate and inflate: link the bundled zlib.
use nphp_zlib_sys as _;

/// libpng's version (`PNG_LIBPNG_VER_STRING`).
pub const PNG_LIBPNG_VER_STRING: &str = "1.6.59";
