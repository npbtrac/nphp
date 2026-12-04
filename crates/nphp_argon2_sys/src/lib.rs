//! libargon2 20190702, the reference implementation of Argon2 from
//! <https://github.com/P-H-C/phc-winner-argon2> (checked against the
//! SHA-512 Alpine Linux publishes for the release, see
//! `argon2/README.md`), built by `build.rs` and linked statically: the
//! library PHP's `password_hash()` uses for `PASSWORD_ARGON2I` and
//! `PASSWORD_ARGON2ID`.
//!
//! Only the functions and constants nphp uses are declared, with the C
//! names and types of `argon2.h` (the library's own symbols carry an
//! `nphp_` prefix, see `build.rs`).

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void};

/// The library's release.
pub const ARGON2_RELEASE: &str = "20190702";

/// `argon2_type`.
pub type argon2_type = c_int;
pub const ARGON2_I: argon2_type = 1;
pub const ARGON2_ID: argon2_type = 2;

/// `ARGON2_VERSION_13`, the version PHP hashes with.
pub const ARGON2_VERSION_13: u32 = 0x13;
/// `ARGON2_OK`.
pub const ARGON2_OK: c_int = 0;

unsafe extern "C" {
    #[link_name = "nphp_argon2_hash"]
    pub fn argon2_hash(
        t_cost: u32,
        m_cost: u32,
        parallelism: u32,
        pwd: *const c_void,
        pwdlen: usize,
        salt: *const c_void,
        saltlen: usize,
        hash: *mut c_void,
        hashlen: usize,
        encoded: *mut c_char,
        encodedlen: usize,
        argon_type: argon2_type,
        version: u32,
    ) -> c_int;
    #[link_name = "nphp_argon2_verify"]
    pub fn argon2_verify(
        encoded: *const c_char,
        pwd: *const c_void,
        pwdlen: usize,
        argon_type: argon2_type,
    ) -> c_int;
    #[link_name = "nphp_argon2_encodedlen"]
    pub fn argon2_encodedlen(
        t_cost: u32,
        m_cost: u32,
        parallelism: u32,
        saltlen: u32,
        hashlen: u32,
        argon_type: argon2_type,
    ) -> usize;
    #[link_name = "nphp_argon2_error_message"]
    pub fn argon2_error_message(error_code: c_int) -> *const c_char;
}
