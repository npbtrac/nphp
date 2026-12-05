//! Builds php-src's adapted lexbor selector engine
//! (`c/lexbor/selectors-adapted/selectors.c`, from php-src's PHP-8.5
//! `ext/dom/lexbor/`, unchanged), which matches CSS selectors on libxml2
//! nodes, and nphp's C API over it (`c/nphp_css_shim.c`). The few PHP
//! definitions the engine uses come from `c/compat/` and the shim.

use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    // lexbor's headers come from nphp_lexbor_sys; libxml2's from
    // nphp_libxml2_sys (its exported folders when it exports them, else
    // the workspace copy).
    let lexbor_include = env::var_os("DEP_NPHP_LEXBOR_INCLUDE")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest_dir.join("../nphp_lexbor_sys"));
    let libxml2_root = manifest_dir.join("../nphp_libxml2_sys");
    let mut c_build = cc::Build::new();
    c_build
        .include(manifest_dir.join("c/compat"))
        .include(manifest_dir.join("c"))
        .include(lexbor_include)
        .include(libxml2_root.join("config"))
        .include(libxml2_root.join("libxml2/include"))
        .define("LEXBOR_STATIC", None)
        .define("LIBXML_STATIC", None)
        .warnings(false)
        .flag_if_supported("-Wno-unknown-warning-option");
    c_build.file("c/lexbor/selectors-adapted/selectors.c");
    c_build.file("c/nphp_css_shim.c");
    c_build.compile("nphp_dom_css");
    println!("cargo:rerun-if-changed=c");
}
