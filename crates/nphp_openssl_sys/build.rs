//! Builds OpenSSL's libssl and libcrypto (`openssl/`) with OpenSSL's own
//! `Configure` and `make`, out of tree in `OUT_DIR`, the way the
//! `openssl-src` crate drives them: static libraries only (`no-shared`),
//! without the
//! command-line tool, the tests and the documentation, and without the
//! parts PHP's openssl extension doesn't use (dynamic engines and
//! modules: the providers are built in) and without QUIC and kernel TLS
//! (`ktls` is off by default), which nphp's TLS clients (libpq and
//! pdo_mysql) don't use. The algorithms are those of
//! Debian's OpenSSL, which PHP's Docker image links (`no-idea no-mdc2
//! no-rc5`), so `openssl_get_cipher_methods()` lists the same.
//!
//! The C compiler and its target flags come from the `cc` crate (so the
//! musl build uses `musl-gcc`); OpenSSL picks the optimisation level
//! itself. `make` joins Cargo's jobserver through `CARGO_MAKEFLAGS`.
//! Needs `perl` and `make`. `glue/` adds the few C helpers the
//! extension needs for OpenSSL's structures and macros.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest_path = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let source_path = manifest_path.join("openssl");
    let output_path = PathBuf::from(env::var("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let build_path = output_path.join("openssl-build");
    if build_path.exists() {
        fs::remove_dir_all(&build_path).expect("the old build folder can be removed");
    }
    fs::create_dir_all(&build_path).expect("the build folder can be made");
    let target_name = env::var("TARGET").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    let compiler_tool = cc::Build::new().warnings(false).get_compiler();
    let mut configure_command = Command::new("perl");
    configure_command
        .current_dir(&build_path)
        .arg(source_path.join("Configure"))
        .arg(find_configure_target(&target_name))
        .args([
            "no-shared",
            "no-tests",
            "no-docs",
            "no-apps",
            "no-module",
            "no-dso",
            "no-engine",
            "no-idea",
            "no-mdc2",
            "no-rc5",
            "no-ssl3",
            "no-zlib",
            "no-comp",
            "no-quic",
            // Kernel TLS needs linux/tls.h, which musl-gcc lacks; it is off
            // by default anyway.
            "no-ktls",
            // Where Debian's OpenSSL (the one PHP's Docker image uses) keeps
            // openssl.cnf and the CA certificates.
            "--openssldir=/usr/lib/ssl",
        ])
        .arg(format!(
            "--prefix={}",
            output_path.join("openssl-install").display()
        ))
        .env("CC", compiler_tool.path());
    for compiler_flag in compiler_tool.args() {
        let flag_text = compiler_flag.to_string_lossy();
        // OpenSSL chooses its own optimisation and debug flags.
        if flag_text.starts_with("-O") || flag_text.starts_with("-g") {
            continue;
        }
        configure_command.arg(compiler_flag);
    }
    if target_env == "musl" {
        // musl-gcc has no Linux kernel headers (`linux/mman.h`), which
        // only the secure heap needs; PHP doesn't use it.
        configure_command.arg("-DOPENSSL_NO_SECURE_MEMORY");
    }
    run_command(&mut configure_command, "OpenSSL's Configure");

    let mut make_command = Command::new("make");
    make_command
        .current_dir(&build_path)
        .args(["build_generated", "libcrypto.a", "libssl.a"]);
    if let Ok(cargo_makeflags) = env::var("CARGO_MAKEFLAGS") {
        make_command.env("MAKEFLAGS", cargo_makeflags);
    } else {
        let job_count = env::var("NUM_JOBS").unwrap_or_else(|_| "1".to_string());
        make_command.arg(format!("-j{job_count}"));
    }
    make_command.env_remove("MFLAGS");
    run_command(&mut make_command, "make for OpenSSL");

    // Names of their own, so the linker can't pick a system libssl or
    // libcrypto.
    fs::copy(
        build_path.join("libcrypto.a"),
        build_path.join("libnphp_openssl_crypto.a"),
    )
    .expect("libcrypto.a was built");
    fs::copy(
        build_path.join("libssl.a"),
        build_path.join("libnphp_openssl_ssl.a"),
    )
    .expect("libssl.a was built");
    cc::Build::new()
        .include(build_path.join("include"))
        .include(source_path.join("include"))
        .file(manifest_path.join("glue/nphp_openssl_glue.c"))
        .warnings(false)
        .compile("nphp_openssl_glue");
    println!("cargo:rustc-link-search=native={}", build_path.display());
    // libssl first: it needs libcrypto.
    println!("cargo:rustc-link-lib=static=nphp_openssl_ssl");
    println!("cargo:rustc-link-lib=static=nphp_openssl_crypto");
    println!(
        "cargo:include={}",
        join_include_paths(&build_path, &source_path)
    );
    println!("cargo:rerun-if-changed=openssl");
    println!("cargo:rerun-if-changed=glue");
    println!("cargo:rerun-if-changed=build.rs");
}

/// OpenSSL's `Configure` target for a Rust target.
fn find_configure_target(target_name: &str) -> &'static str {
    if target_name.starts_with("x86_64-") && target_name.contains("linux") {
        "linux-x86_64"
    } else if target_name.starts_with("aarch64-") && target_name.contains("linux") {
        "linux-aarch64"
    } else if target_name.starts_with("x86_64-apple") {
        "darwin64-x86_64-cc"
    } else if target_name.starts_with("aarch64-apple") {
        "darwin64-arm64-cc"
    } else if target_name.starts_with("i686-") && target_name.contains("linux") {
        "linux-elf"
    } else {
        "linux-generic64"
    }
}

/// The generated headers (in the build folder) and the source ones, for
/// C code that includes OpenSSL's headers (`DEP_NPHP_OPENSSL_INCLUDE`).
fn join_include_paths(build_path: &Path, source_path: &Path) -> String {
    env::join_paths([build_path.join("include"), source_path.join("include")])
        .expect("the include paths have no separator")
        .to_string_lossy()
        .into_owned()
}

fn run_command(build_command: &mut Command, command_name: &str) {
    let exit_status = build_command
        .status()
        .unwrap_or_else(|spawn_error| panic!("{command_name} could not start: {spawn_error}"));
    assert!(
        exit_status.success(),
        "{command_name} failed: {exit_status}"
    );
}
