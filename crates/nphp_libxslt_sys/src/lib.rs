//! Bindings to the vendored libxslt 1.1.45 and libexslt 0.8.25
//! (`libxslt-1.1.45/`), built statically by `build.rs` against
//! `nphp_libxml2_sys`.

#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals)]
#![allow(clippy::missing_safety_doc)]

// Linking libxml2 is this crate's job too: libxslt calls into it.
pub use nphp_libxml2_sys as libxml2_binding;

/// The version libxslt reports (`LIBXSLT_VERSION`).
pub const LIBXSLT_VERSION_NUMBER: i64 = 10145;
/// `LIBXSLT_DOTTED_VERSION`.
pub const LIBXSLT_DOTTED_VERSION_TEXT: &str = "1.1.45";
/// The version libexslt reports (`LIBEXSLT_VERSION`).
pub const LIBEXSLT_VERSION_NUMBER: i64 = 825;
