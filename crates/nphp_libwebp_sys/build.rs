//! Builds libwebp's `libwebp` library (the decoder and the encoder) and
//! `libsharpyuv`, which the encoder uses, the way its `configure` builds
//! them as static libraries: every `.c` file of `src/dec`, `src/enc`,
//! `src/dsp`, `src/utils` and `sharpyuv`. The SIMD files of other targets
//! compile to nothing; on x86-64 the SSE2 code is used (the target's
//! baseline), and the SSE4.1 and AVX2 files are left empty, as they are
//! when the compiler isn't asked for those instruction sets. Without
//! `WEBP_USE_THREAD`, as gd never asks for threads.
//!
//! The headers (`src/webp/decode.h`, `src/webp/encode.h`) are exported to
//! the crates that link against this one: Cargo gives them
//! `DEP_NPHP_LIBWEBP_INCLUDE`, the folder that holds `src/webp/`.

use std::env;
use std::fs;
use std::path::PathBuf;

/// The folders whose `.c` files make up the library.
const SOURCE_FOLDER_ITEMS: &[&str] = &[
    "libwebp/src/dec",
    "libwebp/src/enc",
    "libwebp/src/dsp",
    "libwebp/src/utils",
    "libwebp/sharpyuv",
];

fn main() {
    let mut c_build = cc::Build::new();
    c_build.include("libwebp").warnings(false);
    let mut source_path_items: Vec<String> = Vec::new();
    for folder_name in SOURCE_FOLDER_ITEMS {
        for directory_entry in fs::read_dir(folder_name).expect("libwebp is vendored") {
            let file_name = directory_entry
                .expect("libwebp is readable")
                .file_name()
                .into_string()
                .unwrap_or_default();
            if file_name.ends_with(".c") {
                source_path_items.push(format!("{folder_name}/{file_name}"));
            }
        }
    }
    source_path_items.sort();
    for source_path in &source_path_items {
        c_build.file(source_path);
    }
    c_build.compile("nphp_libwebp");
    let manifest_path = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    println!("cargo:include={}", manifest_path.join("libwebp").display());
    println!("cargo:rerun-if-changed=libwebp");
    println!("cargo:rerun-if-changed=build.rs");
}
