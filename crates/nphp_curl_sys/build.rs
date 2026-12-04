//! Builds libcurl (`curl/`) with nphp's hand-written `config/curl_config.h`
//! the way curl's own `configure` builds the static library on Linux:
//! `-DHAVE_CONFIG_H -DBUILDING_LIBCURL -DCURL_STATICLIB -D_GNU_SOURCE`,
//! every source file that HTTP and HTTPS over rustls need.
//!
//! TLS is rustls-ffi's (the `rustls-ffi` crate, linked into the same
//! binary as Rust code): its header comes from `DEP_RUSTLS_FFI_INCLUDE`.
//! zlib is `nphp_zlib_sys`'s, whose header comes from
//! `DEP_NPHP_ZLIB_INCLUDE`.

use std::env;
use std::path::{Path, PathBuf};

fn main() {
    let manifest_path = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let curl_path = manifest_path.join("curl");
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let os_name = format!(
        "\"{target_arch}-pc-linux-{}\"",
        if target_env == "musl" { "musl" } else { "gnu" }
    );
    let mut c_build = cc::Build::new();
    c_build
        .include(manifest_path.join("config"))
        .include(curl_path.join("include"))
        .include(curl_path.join("lib"))
        .define("HAVE_CONFIG_H", None)
        .define("BUILDING_LIBCURL", None)
        .define("CURL_STATICLIB", None)
        .define("_GNU_SOURCE", None)
        .define("CURL_OS", os_name.as_str())
        .warnings(false);
    if target_env == "musl" {
        c_build.define("HAVE_POSIX_STRERROR_R", "1");
    } else {
        c_build
            .define("HAVE_GLIBC_STRERROR_R", "1")
            .define("HAVE_LINUX_TCP_H", "1");
    }
    if let Ok(rustls_include) = env::var("DEP_RUSTLS_FFI_INCLUDE") {
        c_build.include(rustls_include);
    }
    if let Ok(zlib_include) = env::var("DEP_NPHP_ZLIB_INCLUDE") {
        c_build.include(zlib_include);
    }
    let mut source_path_items = Vec::new();
    collect_source_paths(&curl_path.join("lib"), &mut source_path_items);
    source_path_items.sort();
    for source_path in &source_path_items {
        c_build.file(source_path);
    }
    c_build.compile("nphp_curl");
    println!("cargo:include={}", curl_path.join("include").display());
    println!("cargo:rerun-if-changed=curl");
    println!("cargo:rerun-if-changed=config");
    println!("cargo:rerun-if-changed=build.rs");
}

fn collect_source_paths(folder_path: &Path, source_path_items: &mut Vec<PathBuf>) {
    let Ok(entry_items) = std::fs::read_dir(folder_path) else {
        return;
    };
    for directory_entry in entry_items.flatten() {
        let entry_path = directory_entry.path();
        if entry_path.is_dir() {
            collect_source_paths(&entry_path, source_path_items);
        } else if entry_path
            .extension()
            .is_some_and(|file_extension| file_extension == "c")
        {
            source_path_items.push(entry_path);
        }
    }
}
