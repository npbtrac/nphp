//! Builds the parts of lexbor that its URL parser needs, the way php-src's
//! `ext/lexbor/config.m4` builds its bundled copy, plus nphp's small C API
//! over the parser (`shim/nphp_url_shim.c`).

use std::env;

/// The files of php-src's `ext/lexbor/config.m4` that the URL parser
/// uses: core, encoding, punycode, unicode and url, in its order.
const SOURCE_FILE_ITEMS: &[&str] = &[
    "core/array_obj.c",
    "core/array.c",
    "core/avl.c",
    "core/bst.c",
    "core/conv.c",
    "core/diyfp.c",
    "core/dobject.c",
    "core/dtoa.c",
    "core/hash.c",
    "core/mem.c",
    "core/mraw.c",
    "core/plog.c",
    "core/print.c",
    "core/serialize.c",
    "core/shs.c",
    "core/str.c",
    "core/strtod.c",
    "encoding/decode.c",
    "encoding/encode.c",
    "encoding/encoding.c",
    "encoding/multi.c",
    "encoding/range.c",
    "encoding/res.c",
    "encoding/single.c",
    "punycode/punycode.c",
    "unicode/idna.c",
    "unicode/unicode.c",
    "url/url.c",
];

fn main() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let port_name = if target_os == "windows" {
        "windows_nt"
    } else {
        "posix"
    };
    let mut c_build = cc::Build::new();
    // The sources include each other as "lexbor/core/base.h", from the
    // folder above lexbor/.
    c_build
        .include(".")
        .define("LEXBOR_STATIC", None)
        .warnings(false)
        .flag_if_supported("-Wno-unknown-warning-option")
        .flag_if_supported("-Wno-unterminated-string-initialization");
    for source_file in SOURCE_FILE_ITEMS {
        c_build.file(format!("lexbor/{source_file}"));
    }
    c_build.file(format!("lexbor/ports/{port_name}/lexbor/core/memory.c"));
    c_build.file("shim/nphp_url_shim.c");
    c_build.compile("nphp_lexbor");
    println!("cargo:rerun-if-changed=lexbor");
    println!("cargo:rerun-if-changed=shim");
}
