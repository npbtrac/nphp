//! Builds PCRE2 the way php-src's `ext/pcre/config0.m4` builds its bundled
//! copy: the same source files, `HAVE_CONFIG_H`, `HAVE_MEMMOVE`, 8-bit
//! code units, and JIT where PHP's configure enables it.

use std::env;

/// php-src's `pcrelib_sources` (`ext/pcre/config0.m4`), in its order. The
/// JIT matcher and the Unicode property tables are `#include`d by
/// `pcre2_jit_compile.c` and `pcre2_tables.c`.
const SOURCE_FILE_ITEMS: &[&str] = &[
    "pcre2_auto_possess.c",
    "pcre2_chartables.c",
    "pcre2_chkdint.c",
    "pcre2_compile.c",
    "pcre2_config.c",
    "pcre2_context.c",
    "pcre2_convert.c",
    "pcre2_dfa_match.c",
    "pcre2_error.c",
    "pcre2_extuni.c",
    "pcre2_find_bracket.c",
    "pcre2_jit_compile.c",
    "pcre2_maketables.c",
    "pcre2_match_data.c",
    "pcre2_match.c",
    "pcre2_newline.c",
    "pcre2_ord2utf.c",
    "pcre2_pattern_info.c",
    "pcre2_script_run.c",
    "pcre2_serialize.c",
    "pcre2_string_utils.c",
    "pcre2_study.c",
    "pcre2_substitute.c",
    "pcre2_substring.c",
    "pcre2_tables.c",
    "pcre2_ucd.c",
    "pcre2_valid_utf.c",
    "pcre2_xclass.c",
];

/// The architectures sljit (PCRE2's JIT) supports; PHP's configure turns
/// JIT on for them.
const JIT_ARCH_ITEMS: &[&str] = &[
    "x86",
    "x86_64",
    "arm",
    "aarch64",
    "powerpc",
    "powerpc64",
    "mips",
    "mips64",
    "s390x",
    "riscv32",
    "riscv64",
    "loongarch64",
];

fn main() {
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let mut c_build = cc::Build::new();
    c_build
        .include("pcre2lib")
        .define("HAVE_CONFIG_H", None)
        .define("HAVE_MEMMOVE", None)
        .warnings(false)
        .flag_if_supported("-Wno-implicit-fallthrough");
    if JIT_ARCH_ITEMS.contains(&target_arch.as_str()) {
        c_build.define("HAVE_PCRE_JIT_SUPPORT", "1");
    }
    if target_os == "linux" || target_os == "android" {
        c_build
            .define("HAVE_MEMFD_CREATE", "1")
            .define("HAVE_PRCTL", "1");
    }
    for source_file in SOURCE_FILE_ITEMS {
        c_build.file(format!("pcre2lib/{source_file}"));
    }
    c_build.compile("nphp_pcre2");
    // pcre2.h for C code that uses the bundled PCRE2 (libmagic).
    let manifest_path =
        std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    println!("cargo:include={}", manifest_path.join("pcre2lib").display());
    println!("cargo:rerun-if-changed=pcre2lib");
    println!("cargo:rerun-if-changed=build.rs");
}
