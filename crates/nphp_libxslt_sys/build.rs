//! Builds libxslt and libexslt as one static library against the vendored
//! libxml2 of `nphp_libxml2_sys`. No gcrypt (so no EXSLT crypto
//! functions), debugger, profiler or plugin modules; the options are in
//! `config/`.

/// libxslt's sources (`libxslt/Makefile.am`).
const XSLT_SOURCE_FILE_ITEMS: &[&str] = &[
    "attributes.c",
    "attrvt.c",
    "documents.c",
    "extensions.c",
    "extra.c",
    "functions.c",
    "imports.c",
    "keys.c",
    "namespaces.c",
    "numbers.c",
    "pattern.c",
    "preproc.c",
    "security.c",
    "templates.c",
    "transform.c",
    "variables.c",
    "xslt.c",
    "xsltlocale.c",
    "xsltutils.c",
];

/// libexslt's sources (`libexslt/Makefile.am`).
const EXSLT_SOURCE_FILE_ITEMS: &[&str] = &[
    "common.c",
    "crypto.c",
    "date.c",
    "dynamic.c",
    "exslt.c",
    "functions.c",
    "math.c",
    "saxon.c",
    "sets.c",
    "strings.c",
];

fn main() {
    let libxml2_include_text = std::env::var("DEP_NPHP_LIBXML2_INCLUDE")
        .expect("nphp_libxml2_sys reports its include directories");
    let mut c_build = cc::Build::new();
    // config/ comes first: its config.h is libxslt's, not libxml2's.
    c_build.include("config").include("libxslt-1.1.45");
    for include_dir in libxml2_include_text.split(':') {
        c_build.include(include_dir);
    }
    c_build
        .define("LIBXML_STATIC", None)
        .define("LIBXSLT_STATIC", None)
        .define("LIBEXSLT_STATIC", None)
        .define("IN_LIBXSLT", None)
        .define("_REENTRANT", None)
        .warnings(false)
        .flag_if_supported("-Wno-unknown-warning-option")
        .flag_if_supported("-fno-strict-aliasing");
    for source_file in XSLT_SOURCE_FILE_ITEMS {
        c_build.file(format!("libxslt-1.1.45/libxslt/{source_file}"));
    }
    // libxslt and libexslt both have a functions.c: cc names objects by
    // their path, so the two don't clash.
    for source_file in EXSLT_SOURCE_FILE_ITEMS {
        c_build.file(format!("libxslt-1.1.45/libexslt/{source_file}"));
    }
    c_build.file("shim/nphp_libxslt_shim.c");
    c_build.compile("nphp_libxslt");
    println!("cargo:rerun-if-changed=libxslt-1.1.45");
    println!("cargo:rerun-if-changed=config");
    println!("cargo:rerun-if-changed=shim");
}
