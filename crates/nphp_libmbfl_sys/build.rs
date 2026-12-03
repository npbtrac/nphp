//! Builds libmbfl and php-src's Unicode case mapping the way php-src's
//! `ext/mbstring/config.m4` builds them (its `PHP_MBSTRING_SOURCES`
//! list, `-I` for `libmbfl`, `libmbfl/mbfl`), on nphp's stand-in Zend
//! headers (`include/`), plus nphp's C API over them
//! (`shim/nphp_mbstring_shim.c`). The AVX2 and SSE2 code paths are left
//! out (no `ZEND_INTRIN_*` or `XSSE2`), so the portable C paths run; they
//! give the same results.

/// php-src's libmbfl sources (`ext/mbstring/config.m4`), in its order,
/// and `php_unicode.c`.
const SOURCE_FILE_ITEMS: &[&str] = &[
    "libmbfl/filters/html_entities.c",
    "libmbfl/filters/mbfilter_7bit.c",
    "libmbfl/filters/mbfilter_base64.c",
    "libmbfl/filters/mbfilter_cjk.c",
    "libmbfl/filters/mbfilter_htmlent.c",
    "libmbfl/filters/mbfilter_qprint.c",
    "libmbfl/filters/mbfilter_singlebyte.c",
    "libmbfl/filters/mbfilter_ucs2.c",
    "libmbfl/filters/mbfilter_ucs4.c",
    "libmbfl/filters/mbfilter_utf16.c",
    "libmbfl/filters/mbfilter_utf32.c",
    "libmbfl/filters/mbfilter_utf7.c",
    "libmbfl/filters/mbfilter_utf7imap.c",
    "libmbfl/filters/mbfilter_utf8.c",
    "libmbfl/filters/mbfilter_uuencode.c",
    "libmbfl/mbfl/mbfilter.c",
    "libmbfl/mbfl/mbfilter_8bit.c",
    "libmbfl/mbfl/mbfilter_pass.c",
    "libmbfl/mbfl/mbfilter_wchar.c",
    "libmbfl/mbfl/mbfl_convert.c",
    "libmbfl/mbfl/mbfl_encoding.c",
    "libmbfl/mbfl/mbfl_filter_output.c",
    "libmbfl/mbfl/mbfl_language.c",
    "libmbfl/mbfl/mbfl_memory_device.c",
    "libmbfl/mbfl/mbfl_string.c",
    "libmbfl/nls/nls_de.c",
    "libmbfl/nls/nls_en.c",
    "libmbfl/nls/nls_ja.c",
    "libmbfl/nls/nls_kr.c",
    "libmbfl/nls/nls_neutral.c",
    "libmbfl/nls/nls_ru.c",
    "libmbfl/nls/nls_uni.c",
    "libmbfl/nls/nls_zh.c",
    "libmbfl/nls/nls_hy.c",
    "libmbfl/nls/nls_tr.c",
    "libmbfl/nls/nls_ua.c",
    "php_unicode.c",
];

fn main() {
    let mut c_build = cc::Build::new();
    c_build
        .include("include")
        .include("mbstring")
        .include("mbstring/libmbfl")
        .include("mbstring/libmbfl/mbfl")
        .warnings(false)
        .flag_if_supported("-fwrapv")
        .flag_if_supported("-Wno-implicit-fallthrough");
    for source_file in SOURCE_FILE_ITEMS {
        c_build.file(format!("mbstring/{source_file}"));
    }
    c_build.file("shim/nphp_mbstring_shim.c");
    c_build.compile("nphp_libmbfl");
    println!("cargo:rerun-if-changed=mbstring");
    println!("cargo:rerun-if-changed=include");
    println!("cargo:rerun-if-changed=shim");
}
