//! Builds libargon2's portable reference code (`argon2/src`, without the
//! SSE `opt.c`) as a static library. Every symbol it exports gets an
//! `nphp_` prefix, so its plain names (`initialize`, `blake2b`, ...) can't
//! clash with another library linked into nphp.

use std::env;
use std::path::PathBuf;

/// The C files, relative to `argon2/src`.
const SOURCE_FILE_ITEMS: &[&str] = &[
    "argon2.c",
    "core.c",
    "encoding.c",
    "ref.c",
    "thread.c",
    "blake2/blake2b.c",
];

/// Every global symbol of those files (`nm -g --defined-only`).
const EXPORTED_SYMBOL_ITEMS: &[&str] = &[
    "allocate_memory",
    "argon2_ctx",
    "argon2d_ctx",
    "argon2d_hash_encoded",
    "argon2d_hash_raw",
    "argon2d_verify",
    "argon2d_verify_ctx",
    "argon2_encodedlen",
    "argon2_error_message",
    "argon2_hash",
    "argon2i_ctx",
    "argon2id_ctx",
    "argon2id_hash_encoded",
    "argon2id_hash_raw",
    "argon2id_verify",
    "argon2id_verify_ctx",
    "argon2i_hash_encoded",
    "argon2i_hash_raw",
    "argon2i_verify",
    "argon2i_verify_ctx",
    "argon2_thread_create",
    "argon2_thread_exit",
    "argon2_thread_join",
    "argon2_type2string",
    "argon2_verify",
    "argon2_verify_ctx",
    "b64len",
    "blake2b",
    "blake2b_final",
    "blake2b_init",
    "blake2b_init_key",
    "blake2b_init_param",
    "blake2b_long",
    "blake2b_update",
    "clear_internal_memory",
    "copy_block",
    "decode_string",
    "encode_string",
    "fill_first_blocks",
    "fill_memory_blocks",
    "fill_segment",
    "finalize",
    "FLAG_clear_internal_memory",
    "free_memory",
    "index_alpha",
    "init_block_value",
    "initial_hash",
    "initialize",
    "numlen",
    "secure_wipe_memory",
    "validate_inputs",
    "xor_block",
];

fn main() {
    let manifest_path = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let library_path = manifest_path.join("argon2");
    let mut c_build = cc::Build::new();
    c_build
        .include(library_path.join("include"))
        .include(library_path.join("src"))
        .warnings(false);
    for source_file in SOURCE_FILE_ITEMS {
        c_build.file(library_path.join("src").join(source_file));
    }
    for symbol_name in EXPORTED_SYMBOL_ITEMS {
        c_build.define(symbol_name, Some(format!("nphp_{symbol_name}").as_str()));
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        println!("cargo:rustc-link-lib=pthread");
    }
    c_build.compile("nphp_argon2");
    println!("cargo:rerun-if-changed=argon2");
    println!("cargo:rerun-if-changed=build.rs");
}
