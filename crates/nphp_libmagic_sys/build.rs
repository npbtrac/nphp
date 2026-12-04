//! Builds php-src's bundled libmagic (`fileinfo/libmagic`, with the
//! compiled magic database `fileinfo/data_file.c`) the way php-src's
//! `ext/fileinfo/config.m4` builds it on Linux (the sources of
//! `libmagic_sources`, `strcasestr()` from the C library), on `shim/`:
//! the PHP API libmagic calls (`php.h`, `php_libmagic.h`), with PCRE2 from
//! `nphp_pcre2_sys` (`DEP_NPHP_PCRE2_INCLUDE`).

use std::env;
use std::path::PathBuf;

/// php-src's `libmagic_sources`.
const LIBMAGIC_SOURCE_ITEMS: &[&str] = &[
    "apprentice.c",
    "apptype.c",
    "ascmagic.c",
    "buffer.c",
    "cdf_time.c",
    "cdf.c",
    "compress.c",
    "der.c",
    "encoding.c",
    "fsmagic.c",
    "funcs.c",
    "is_csv.c",
    "is_json.c",
    "is_simh.c",
    "is_tar.c",
    "magic.c",
    "print.c",
    "readcdf.c",
    "softmagic.c",
];

fn main() {
    let manifest_path = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let libmagic_path = manifest_path.join("fileinfo/libmagic");
    let mut c_build = cc::Build::new();
    c_build
        .include(manifest_path.join("shim"))
        .include(&libmagic_path)
        .define("_GNU_SOURCE", None)
        .define("PCRE2_STATIC", None)
        .warnings(false);
    if let Ok(pcre2_include) = env::var("DEP_NPHP_PCRE2_INCLUDE") {
        c_build.include(pcre2_include);
    }
    for source_name in LIBMAGIC_SOURCE_ITEMS {
        c_build.file(libmagic_path.join(source_name));
    }
    c_build.file(manifest_path.join("shim/php_shim.c"));
    c_build.compile("nphp_libmagic");
    println!("cargo:rerun-if-changed=fileinfo");
    println!("cargo:rerun-if-changed=shim");
    println!("cargo:rerun-if-changed=build.rs");
}
