//! Builds libjpeg-turbo's libjpeg API library the way its CMake build
//! makes `jpeg-static` on Linux with the default options (libjpeg v6b
//! API/ABI, arithmetic coding on), but without the SIMD extensions (they
//! need nasm on x86-64): the `JPEG_SOURCES` of `CMakeLists.txt`, where the
//! files of `src/wrapper/` compile a module once per data precision (8,
//! 12 and 16 bits), plus `jaricom.c`, `jcarith.c` and `jdarith.c`.
//!
//! The headers (`jpeglib.h`, `jerror.h` and the generated `jconfig.h`) are
//! exported to the crates that link against this one: Cargo gives them
//! `DEP_NPHP_LIBJPEG_INCLUDE`, a list of folders separated by the
//! platform's path separator.

use std::env;
use std::fs;
use std::path::PathBuf;

/// The `.c` files that other modules `#include`, never compiled alone.
const INCLUDED_SOURCE_ITEMS: &[&str] = &[
    "jccolext.c",
    "jdcol565.c",
    "jdcolext.c",
    "jdmrg565.c",
    "jdmrgext.c",
    "jstdhuff.c",
];

fn main() {
    let mut c_build = cc::Build::new();
    c_build
        .include("libjpeg/generated")
        .include("libjpeg/src")
        .warnings(false);
    let mut source_path_items: Vec<String> = Vec::new();
    for folder_name in ["libjpeg/src", "libjpeg/src/wrapper"] {
        for directory_entry in fs::read_dir(folder_name).expect("libjpeg is vendored") {
            let file_name = directory_entry
                .expect("libjpeg is readable")
                .file_name()
                .into_string()
                .unwrap_or_default();
            if !file_name.ends_with(".c") || INCLUDED_SOURCE_ITEMS.contains(&file_name.as_str()) {
                continue;
            }
            let wrapped_path = format!(
                "libjpeg/src/wrapper/{}-8.c",
                file_name.trim_end_matches(".c")
            );
            // A module with wrappers is compiled only through them.
            if folder_name == "libjpeg/src" && fs::metadata(&wrapped_path).is_ok() {
                continue;
            }
            source_path_items.push(format!("{folder_name}/{file_name}"));
        }
    }
    source_path_items.sort();
    for source_path in &source_path_items {
        c_build.file(source_path);
    }
    c_build.compile("nphp_libjpeg");
    let manifest_path = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let include_path = env::join_paths([
        manifest_path.join("libjpeg/generated"),
        manifest_path.join("libjpeg/src"),
    ])
    .expect("the include folders have no separator in their names");
    println!("cargo:include={}", include_path.to_string_lossy());
    println!("cargo:rerun-if-changed=libjpeg");
    println!("cargo:rerun-if-changed=build.rs");
}
