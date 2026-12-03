//! Builds libzip the way its CMake build makes the static library on
//! Linux, without bzip2, xz, zstd and the AES crypto backends: the
//! `ZIP_SOURCES` of `lib/CMakeLists.txt` with the Unix file and random
//! sources (every `.c` file in `libzip/lib`), on the bundled zlib, whose
//! headers `nphp_zlib_sys` exports as `DEP_NPHP_ZLIB_INCLUDE`.

use std::env;
use std::fs;

fn main() {
    let zlib_include = env::var("DEP_NPHP_ZLIB_INCLUDE").unwrap_or_default();
    let pointer_width = env::var("CARGO_CFG_TARGET_POINTER_WIDTH").unwrap_or_default();
    let size_width = if pointer_width == "32" { "4" } else { "8" };
    let mut c_build = cc::Build::new();
    c_build
        .include("libzip/generated")
        .include("libzip/lib")
        .include(&zlib_include)
        .define("HAVE_CONFIG_H", None)
        // `off_t` is 64 bits everywhere, as libzip's CMake build makes it.
        .define("_FILE_OFFSET_BITS", "64")
        .define("SIZEOF_OFF_T", "8")
        .define("SIZEOF_SIZE_T", size_width)
        .warnings(false);
    let mut source_name_items: Vec<String> = fs::read_dir("libzip/lib")
        .expect("libzip/lib is vendored")
        .filter_map(|directory_entry| {
            let file_name = directory_entry.ok()?.file_name().into_string().ok()?;
            file_name.ends_with(".c").then_some(file_name)
        })
        .collect();
    source_name_items.sort();
    for source_name in &source_name_items {
        c_build.file(format!("libzip/lib/{source_name}"));
    }
    c_build.file("libzip/generated/zip_err_str.c");
    c_build.compile("nphp_libzip");
    println!("cargo:rerun-if-changed=libzip");
    println!("cargo:rerun-if-changed=build.rs");
}
