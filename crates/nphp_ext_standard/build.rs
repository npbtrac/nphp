//! Builds the resolver shim (`c/nphp_dns_shim.c`) that `dns_get_record()`,
//! `dns_check_record()` and `dns_get_mx()` query DNS through, the system
//! resolver as php-src uses it. glibc keeps `res_nsearch()` in libresolv
//! before 2.34 (and still ships the library after); musl has `res_search()`
//! in libc itself, so the static musl build needs nothing more.

use std::env;

fn main() {
    println!("cargo:rerun-if-changed=c");
    if env::var("CARGO_CFG_UNIX").is_err() {
        return;
    }
    cc::Build::new()
        .file("c/nphp_dns_shim.c")
        .warnings(true)
        .compile("nphp_dns_shim");
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_env == "gnu" || matches!(target_os.as_str(), "macos" | "ios") {
        println!("cargo:rustc-link-lib=resolv");
    }
}
