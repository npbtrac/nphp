//! Builds zlib the way its own `configure` builds the static library on a
//! Unix system (`HAVE_UNISTD_H`, `HAVE_STDARG_H`): every source file of
//! the library, the gzip file functions included.
//!
//! The headers are exported to the crates that link against this one
//! (the bundled libraries that need zlib, like libzip): Cargo gives them
//! `DEP_NPHP_ZLIB_INCLUDE`, the folder with `zlib.h` and `zconf.h`.

use std::env;
use std::path::PathBuf;

/// zlib's `OBJZ` and `OBJG` (`Makefile.in`), in its order.
const SOURCE_FILE_ITEMS: &[&str] = &[
    "adler32.c",
    "crc32.c",
    "deflate.c",
    "infback.c",
    "inffast.c",
    "inflate.c",
    "inftrees.c",
    "trees.c",
    "zutil.c",
    "compress.c",
    "uncompr.c",
    "gzclose.c",
    "gzlib.c",
    "gzread.c",
    "gzwrite.c",
];

fn main() {
    let target_family = env::var("CARGO_CFG_TARGET_FAMILY").unwrap_or_default();
    let mut c_build = cc::Build::new();
    c_build.include("zlib").warnings(false);
    if target_family == "unix" {
        c_build
            .define("HAVE_UNISTD_H", "1")
            .define("HAVE_STDARG_H", "1");
    }
    for source_file in SOURCE_FILE_ITEMS {
        c_build.file(format!("zlib/{source_file}"));
    }
    c_build.compile("nphp_zlib");
    let manifest_path = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    println!("cargo:include={}", manifest_path.join("zlib").display());
    println!("cargo:rerun-if-changed=zlib");
    println!("cargo:rerun-if-changed=build.rs");
}
