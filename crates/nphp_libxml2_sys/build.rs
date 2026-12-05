//! Builds libxml2 as a static library: the core parser and tree, HTML,
//! output, XPath, XPointer, XInclude, C14N, validation (DTD, XML Schema,
//! RELAX NG), the pattern matcher, the reader and the writer. No network
//! (nanohttp, nanoftp), zlib, lzma, ICU, catalogs or modules; encodings
//! other than libxml2's built-in ones go through the C library's
//! `iconv(3)`, as PHP's own libxml2 does. The options are in
//! `config/libxml/xmlversion.h`.

/// The sources of libxml2's `meson.build` for those options.
const SOURCE_FILE_ITEMS: &[&str] = &[
    "buf.c",
    "chvalid.c",
    "dict.c",
    "entities.c",
    "encoding.c",
    "error.c",
    "globals.c",
    "hash.c",
    "list.c",
    "parser.c",
    "parserInternals.c",
    "SAX2.c",
    "threads.c",
    "tree.c",
    "uri.c",
    "valid.c",
    "xmlIO.c",
    "xmlmemory.c",
    "xmlstring.c",
    "c14n.c",
    "HTMLparser.c",
    "HTMLtree.c",
    "xmlsave.c",
    "pattern.c",
    "xmlreader.c",
    "xmlregexp.c",
    "xmlunicode.c",
    "SAX.c",
    "relaxng.c",
    "xmlschemas.c",
    "xmlschemastypes.c",
    "xmlwriter.c",
    "xinclude.c",
    "xpath.c",
    "xlink.c",
    "xpointer.c",
];

fn main() {
    let mut c_build = cc::Build::new();
    // config/ comes first: it holds config.h and the generated
    // libxml/xmlversion.h.
    c_build
        .include("config")
        .include("libxml2/include")
        .include("libxml2")
        .define("LIBXML_STATIC", None)
        .define("_REENTRANT", None)
        .warnings(false)
        .flag_if_supported("-Wno-unknown-warning-option")
        .flag_if_supported("-fno-strict-aliasing");
    for source_file in SOURCE_FILE_ITEMS {
        c_build.file(format!("libxml2/{source_file}"));
    }
    c_build.file("shim/nphp_libxml2_shim.c");
    c_build.file("shim/nphp_xml_compat.c");
    c_build.compile("nphp_libxml2");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "macos" {
        println!("cargo:rustc-link-lib=iconv");
    }
    // musl keeps the math functions in libc.a; asking for `m` there makes
    // the linker pick the host's glibc libm.a, which can't link statically.
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env != "musl" {
        println!("cargo:rustc-link-lib=m");
    }
    // Other `*_sys` crates that build C code against these headers (libxslt)
    // read them as `DEP_NPHP_LIBXML2_INCLUDE`.
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    println!("cargo:include={manifest_dir}/config:{manifest_dir}/libxml2/include");
    println!("cargo:rerun-if-changed=libxml2");
    println!("cargo:rerun-if-changed=config");
    println!("cargo:rerun-if-changed=shim");
}
