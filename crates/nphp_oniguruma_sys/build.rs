//! Builds Oniguruma the way its `src/Makefile.am` builds `libonig` (the
//! same source files, without the POSIX API), on nphp's hand-written
//! `config.h`.

/// `libonig_la_SOURCES` (`src/Makefile.am`), in its order, without the
/// headers. `unicode.c` `#include`s the Unicode data files.
const SOURCE_FILE_ITEMS: &[&str] = &[
    "regparse.c",
    "regcomp.c",
    "regexec.c",
    "regenc.c",
    "regerror.c",
    "regext.c",
    "regsyntax.c",
    "regtrav.c",
    "regversion.c",
    "st.c",
    "reggnu.c",
    "unicode.c",
    "unicode_unfold_key.c",
    "unicode_fold1_key.c",
    "unicode_fold2_key.c",
    "unicode_fold3_key.c",
    "ascii.c",
    "utf8.c",
    "utf16_be.c",
    "utf16_le.c",
    "utf32_be.c",
    "utf32_le.c",
    "euc_jp.c",
    "euc_jp_prop.c",
    "sjis.c",
    "sjis_prop.c",
    "iso8859_1.c",
    "iso8859_2.c",
    "iso8859_3.c",
    "iso8859_4.c",
    "iso8859_5.c",
    "iso8859_6.c",
    "iso8859_7.c",
    "iso8859_8.c",
    "iso8859_9.c",
    "iso8859_10.c",
    "iso8859_11.c",
    "iso8859_13.c",
    "iso8859_14.c",
    "iso8859_15.c",
    "iso8859_16.c",
    "euc_tw.c",
    "euc_kr.c",
    "big5.c",
    "gb18030.c",
    "koi8_r.c",
    "cp1251.c",
    "onig_init.c",
];

fn main() {
    let mut c_build = cc::Build::new();
    c_build
        .include("oniguruma")
        .warnings(false)
        .flag_if_supported("-fwrapv");
    for source_file in SOURCE_FILE_ITEMS {
        c_build.file(format!("oniguruma/{source_file}"));
    }
    c_build.compile("nphp_oniguruma");
    println!("cargo:rerun-if-changed=oniguruma");
}
