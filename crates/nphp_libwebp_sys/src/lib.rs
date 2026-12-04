//! libwebp 1.6.0, the release of <https://developers.google.com/speed/webp>
//! (`libwebp-1.6.0.tar.gz`, checked against its GPG signature, made with
//! the WebP release signing key 6B0E6B70976DE303EDF2F601F9C3D6BDB8232B5D),
//! built by `build.rs` and linked statically, so nphp needs no system
//! libwebp and works the same on musl. See `README.md`.
//!
//! Only C code uses it (the bundled libgd's `gd_webp.c`), through the
//! headers this crate exports (`DEP_NPHP_LIBWEBP_INCLUDE`), so no
//! function is declared here.

/// libwebp's version.
pub const LIBWEBP_VERSION: &str = "1.6.0";
