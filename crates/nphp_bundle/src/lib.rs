//! nphp's bundle format (#20): a site's files compiled ahead of time into
//! one file.
//!
//! `nphp compile <folder> -o <bundle>` compiles every PHP file of a folder
//! and writes one bundle. For each file the bundle holds its path relative
//! to the compiled folder, its original bytes and, for a PHP file, its
//! compiled unit (see `nphp_compiler::unit_file`). A server runs a site
//! from an ordered list of bundles, its layers, so it never parses or
//! compiles while serving requests.
//!
//! - [`bundle_format`]: the file layout, [`BundleBuilder`] that writes it
//!   and [`BundleView`] that reads it in place;
//! - [`path_pattern`]: the patterns that choose which other files are
//!   bundled (`--data '*.css'`);
//! - [`folder_scan`]: the files of a folder, in a fixed order;
//! - [`loaded_bundle`]: a checked bundle in memory, shared by requests;
//! - [`layered_site`]: a site's layers mounted over the disk, as the
//!   file tree a request runs with.
//!
//! A bundle is hostile input: whatever its bytes, opening it gives an
//! error, never a panic, a hang or a huge allocation.

pub mod bundle_format;
pub mod folder_scan;
pub mod layered_site;
pub mod loaded_bundle;
pub mod path_pattern;

pub use bundle_format::{
    BUNDLE_FORMAT_VERSION, BundleBuilder, BundleEntry, BundleError, BundleSetting, BundleView,
    EntryKind, check_relative_path, open_bundle,
};
