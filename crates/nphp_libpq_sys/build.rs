//! Builds the libpq of PostgreSQL 18.6 (`postgresql/`) as a static
//! library, as its own makefiles build `libpq.a` with the parts of
//! `libpgcommon_shlib.a` and `libpgport_shlib.a` it links, with TLS on the
//! bundled OpenSSL (`nphp_openssl_sys`'s libssl and libcrypto, whose
//! headers come from `DEP_NPHP_OPENSSL_INCLUDE`; `--with-ssl=openssl`),
//! without GSSAPI and OAuth's libcurl flow.
//!
//! The headers configure would generate are nphp's own, in `include/`.
//! Every file is compiled with `include/nphp_libpq_rename.h` included
//! first, which gives every global symbol an `nphp_` prefix, so none can
//! clash with a system libpq or another library linked into nphp.

use std::env;
use std::path::PathBuf;

/// The files of `libpq.a`, relative to `postgresql/src/interfaces/libpq`.
const LIBPQ_FILE_ITEMS: &[&str] = &[
    "fe-auth-oauth.c",
    "fe-auth-scram.c",
    "fe-auth.c",
    "fe-cancel.c",
    "fe-connect.c",
    "fe-exec.c",
    "fe-lobj.c",
    "fe-misc.c",
    "fe-print.c",
    "fe-protocol3.c",
    "fe-secure-common.c",
    "fe-secure-openssl.c",
    "fe-secure.c",
    "fe-trace.c",
    "libpq-events.c",
    "pqexpbuffer.c",
];

/// The files of `src/common` libpq links (with OpenSSL, its hashes and
/// HMAC come from libcrypto).
const COMMON_FILE_ITEMS: &[&str] = &[
    "base64.c",
    "cryptohash_openssl.c",
    "encnames.c",
    "hmac_openssl.c",
    "ip.c",
    "jsonapi.c",
    "link-canary.c",
    "md5_common.c",
    "pg_prng.c",
    "saslprep.c",
    "scram-common.c",
    "string.c",
    "unicode_norm.c",
    "wchar.c",
];

/// The files of `src/port` libpq links on every system.
const PORT_FILE_ITEMS: &[&str] = &[
    "chklocale.c",
    "inet_net_ntop.c",
    "pg_strong_random.c",
    "pgstrcasecmp.c",
    "snprintf.c",
    "strerror.c",
    "strlcat.c",
    "strlcpy.c",
    "timingsafe_bcmp.c",
];

fn main() {
    let manifest_path = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let source_path = manifest_path.join("postgresql");
    let include_path = manifest_path.join("include");
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let mut c_build = cc::Build::new();
    // OpenSSL's headers: the generated ones in its build folder, then the
    // source ones.
    let openssl_include =
        env::var_os("DEP_NPHP_OPENSSL_INCLUDE").expect("nphp_openssl_sys gives its include paths");
    for include_path in env::split_paths(&openssl_include) {
        c_build.include(include_path);
    }
    c_build
        .flag("-include")
        .flag(
            include_path
                .join("nphp_libpq_rename.h")
                .to_string_lossy()
                .as_ref(),
        )
        .include(&include_path)
        .include(source_path.join("src/include"))
        .include(source_path.join("src/interfaces/libpq"))
        .include(source_path.join("src/port"))
        .include(source_path.join("src/common"))
        .define("FRONTEND", None)
        .define("_REENTRANT", None)
        .define("_THREAD_SAFE", None)
        .define("SO_MAJOR_VERSION", Some("5"))
        // src/common/Makefile builds jsonapi_shlib.o so.
        .define("JSONAPI_USE_PQEXPBUFFER", None)
        .flag_if_supported("-fno-strict-aliasing")
        .flag_if_supported("-fwrapv")
        .warnings(false);
    if target_os == "macos" {
        c_build.define("_DARWIN_C_SOURCE", None);
    } else {
        c_build.define("_GNU_SOURCE", None);
    }
    for file_name in LIBPQ_FILE_ITEMS {
        c_build.file(source_path.join("src/interfaces/libpq").join(file_name));
    }
    for file_name in COMMON_FILE_ITEMS {
        c_build.file(source_path.join("src/common").join(file_name));
    }
    for file_name in PORT_FILE_ITEMS {
        c_build.file(source_path.join("src/port").join(file_name));
    }
    if target_os == "macos" {
        // macOS has getpeereid() but no explicit_bzero().
        c_build.file(source_path.join("src/port/explicit_bzero.c"));
    } else {
        c_build.file(source_path.join("src/port/getpeereid.c"));
    }
    c_build.compile("nphp_libpq");
    if target_os != "windows" {
        println!("cargo:rustc-link-lib=pthread");
    }
    println!("cargo:rerun-if-changed=postgresql");
    println!("cargo:rerun-if-changed=include");
    println!("cargo:rerun-if-changed=build.rs");
}
