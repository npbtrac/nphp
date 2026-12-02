//! Builds uriparser the way php-src's `ext/uri/config.m4` builds its
//! bundled copy (ANSI characters only, a static build), plus nphp's small
//! C API over it (`shim/nphp_uri_shim.c`).

/// php-src's `URIPARSER_SOURCES` (`ext/uri/config.m4`), in its order.
const SOURCE_FILE_ITEMS: &[&str] = &[
    "UriCommon.c",
    "UriCompare.c",
    "UriCopy.c",
    "UriEscape.c",
    "UriFile.c",
    "UriIp4.c",
    "UriIp4Base.c",
    "UriMemory.c",
    "UriNormalize.c",
    "UriNormalizeBase.c",
    "UriParse.c",
    "UriParseBase.c",
    "UriQuery.c",
    "UriRecompose.c",
    "UriResolve.c",
    "UriSetFragment.c",
    "UriSetHostAuto.c",
    "UriSetHostCommon.c",
    "UriSetHostIp4.c",
    "UriSetHostIp6.c",
    "UriSetHostIpFuture.c",
    "UriSetHostRegName.c",
    "UriSetPath.c",
    "UriSetPort.c",
    "UriSetQuery.c",
    "UriSetScheme.c",
    "UriSetUserInfo.c",
    "UriShorten.c",
    "UriVersion.c",
];

fn main() {
    let mut c_build = cc::Build::new();
    c_build
        .include("uriparser/include")
        .include("uriparser/src")
        .define("URI_ENABLE_ANSI", "1")
        .define("URI_NO_UNICODE", "1")
        .define("URI_STATIC_BUILD", None)
        .warnings(false);
    for source_file in SOURCE_FILE_ITEMS {
        c_build.file(format!("uriparser/src/{source_file}"));
    }
    c_build.file("shim/nphp_uri_shim.c");
    c_build.compile("nphp_uriparser");
    println!("cargo:rerun-if-changed=uriparser");
    println!("cargo:rerun-if-changed=shim");
}
