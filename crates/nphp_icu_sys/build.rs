//! Builds ICU4C's common and i18n libraries (`icu-79.1/common`,
//! `icu-79.1/i18n`, the files their `sources.txt` list) as one static C++
//! library. The data is not compiled into C: ICU starts with its empty
//! stub data (`stubdata/stubdata.cpp`) and `src/lib.rs` hands it the full
//! data file `icu-79.1/data/icudt79l.dat` with `udata_setCommonData()`.
//!
//! Function names are not versioned (`U_DISABLE_RENAMING`): nphp links
//! only this ICU. Plugins and loading data from files on disk at run time
//! stay off.

/// The defines every ICU source is built with.
const COMMON_DEFINE_ITEMS: &[(&str, &str)] = &[
    ("U_STATIC_IMPLEMENTATION", "1"),
    ("U_DISABLE_RENAMING", "1"),
    ("U_ENABLE_DYLOAD", "0"),
    ("U_CHECK_DYLOAD", "0"),
    ("U_ATTRIBUTE_DEPRECATED", ""),
    ("U_HAVE_STD_STRING", "1"),
    ("UNISTR_FROM_CHAR_EXPLICIT", "explicit"),
    ("UNISTR_FROM_STRING_EXPLICIT", "explicit"),
    ("_REENTRANT", "1"),
];

fn main() {
    let common_object_items = compile_library_objects("common", "U_COMMON_IMPLEMENTATION");
    let i18n_object_items = compile_library_objects("i18n", "U_I18N_IMPLEMENTATION");
    let mut stub_build = create_icu_build();
    stub_build
        .define("U_COMMON_IMPLEMENTATION", "1")
        .file("icu-79.1/stubdata/stubdata.cpp");
    let stub_object_items = stub_build.compile_intermediates();
    let mut archive_build = create_icu_build();
    archive_build
        .objects(common_object_items)
        .objects(i18n_object_items)
        .objects(stub_object_items)
        .compile("nphp_icu");
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env != "musl" {
        println!("cargo:rustc-link-lib=m");
    }
    println!("cargo:rerun-if-changed=icu-79.1");
}

/// The object files of one ICU library: the `.cpp` files its
/// `sources.txt` lists, built with its `*_IMPLEMENTATION` define.
fn compile_library_objects(
    library_dir: &str,
    implementation_define: &str,
) -> Vec<std::path::PathBuf> {
    let source_list_text = std::fs::read_to_string(format!("icu-79.1/{library_dir}/sources.txt"))
        .expect("each ICU library has a sources.txt");
    let mut library_build = create_icu_build();
    library_build.define(implementation_define, "1");
    for source_file in source_list_text
        .lines()
        .map(str::trim)
        .filter(|source_line| !source_line.is_empty())
    {
        library_build.file(format!("icu-79.1/{library_dir}/{source_file}"));
    }
    library_build.compile_intermediates()
}

/// A C++17 build with ICU's include directories and defines.
fn create_icu_build() -> cc::Build {
    let mut icu_build = cc::Build::new();
    icu_build
        .cpp(true)
        .std("c++17")
        .include("icu-79.1/common")
        .include("icu-79.1/i18n")
        .warnings(false)
        .flag_if_supported("-Wno-unknown-warning-option")
        .flag_if_supported("-fno-strict-aliasing");
    for (define_name, define_value) in COMMON_DEFINE_ITEMS {
        icu_build.define(define_name, *define_value);
    }
    icu_build
}
