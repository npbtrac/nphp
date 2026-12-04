//! libjpeg-turbo 3.2.1, the release of <https://libjpeg-turbo.org/>
//! (`libjpeg-turbo-3.2.1.tar.gz`, checked against its GPG signature, made
//! with the project's signing key 0338C8D8D9FDA62CF9C421BD7EC2DBB6F4DBF434,
//! and the SHA-256 GitHub publishes for the release asset), built by
//! `build.rs` and linked statically, so nphp needs no system libjpeg and
//! works the same on musl. See `README.md`.
//!
//! Only C code uses it (the bundled libgd's `gd_jpeg.c`), through the
//! headers this crate exports (`DEP_NPHP_LIBJPEG_INCLUDE`), so no
//! function is declared here.

/// libjpeg-turbo's version (`LIBJPEG_TURBO_VERSION`).
pub const LIBJPEG_TURBO_VERSION: &str = "3.2.1";

/// The libjpeg API version it emulates (`JPEG_LIB_VERSION`): 6b.
pub const JPEG_LIB_VERSION: i64 = 62;
