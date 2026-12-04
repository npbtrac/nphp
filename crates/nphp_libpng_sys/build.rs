//! Builds libpng the way its `configure` builds the static library with
//! the default options (the configuration of `scripts/pnglibconf.h.prebuilt`),
//! on the bundled zlib, whose headers `nphp_zlib_sys` exports as
//! `DEP_NPHP_ZLIB_INCLUDE`. The hardware filter code (ARM NEON, Intel
//! SSE, ...) is switched off, so every target compiles the same C files:
//! it only speeds up reading, the decoded rows are the same.
//!
//! The headers (`png.h`, `pngconf.h`, `pnglibconf.h`) are exported to the
//! crates that link against this one: Cargo gives them
//! `DEP_NPHP_LIBPNG_INCLUDE`, a list of folders separated by the
//! platform's path separator.

use std::env;
use std::path::PathBuf;

/// libpng's `libpng_la_SOURCES` (`Makefile.am`), without the headers.
const SOURCE_FILE_ITEMS: &[&str] = &[
    "png.c",
    "pngerror.c",
    "pngget.c",
    "pngmem.c",
    "pngpread.c",
    "pngread.c",
    "pngrio.c",
    "pngrtran.c",
    "pngrutil.c",
    "pngset.c",
    "pngtrans.c",
    "pngwio.c",
    "pngwrite.c",
    "pngwtran.c",
    "pngwutil.c",
];

fn main() {
    let zlib_include = env::var("DEP_NPHP_ZLIB_INCLUDE").unwrap_or_default();
    let mut c_build = cc::Build::new();
    c_build
        .include("libpng/generated")
        .include("libpng")
        .include(&zlib_include)
        .define("PNG_ARM_NEON_OPT", "0")
        .define("PNG_INTEL_SSE_OPT", "0")
        .define("PNG_MIPS_MSA_OPT", "0")
        .define("PNG_MIPS_MMI_OPT", "0")
        .define("PNG_POWERPC_VSX_OPT", "0")
        .define("PNG_LOONGARCH_LSX_OPT", "0")
        .define("PNG_RISCV_RVV_OPT", "0")
        .warnings(false);
    for source_file in SOURCE_FILE_ITEMS {
        c_build.file(format!("libpng/{source_file}"));
    }
    c_build.compile("nphp_libpng");
    let manifest_path = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let include_path = env::join_paths([
        manifest_path.join("libpng/generated"),
        manifest_path.join("libpng"),
    ])
    .expect("the include folders have no separator in their names");
    println!("cargo:include={}", include_path.to_string_lossy());
    println!("cargo:rerun-if-changed=libpng");
    println!("cargo:rerun-if-changed=build.rs");
}
