//! PCRE2 as PHP 8.5 bundles it: the 10.44 sources of php-src's
//! `ext/pcre/pcre2lib` (from the `php-8.5.13` tag), built by `build.rs`
//! with PHP's settings and linked statically. Using PHP's own copy means
//! patterns compile and match exactly as in the reference PHP.
//!
//! Only the functions and constants nphp uses are declared, with the C
//! names and types of `pcre2.h` (8-bit code units). To update PCRE2,
//! replace `pcre2lib/` with the copy of the PHP version the test
//! environment image runs (`docker/Dockerfile`), keeping nphp's
//! `config.h` header comment and settings.

#![allow(non_camel_case_types)]

use std::ffi::{c_int, c_void};

/// A compiled pattern (`pcre2_code_8`).
#[repr(C)]
pub struct pcre2_code_8 {
    _opaque_data: [u8; 0],
}

/// Compile options (`pcre2_compile_context_8`).
#[repr(C)]
pub struct pcre2_compile_context_8 {
    _opaque_data: [u8; 0],
}

/// Match limits and the JIT stack (`pcre2_match_context_8`).
#[repr(C)]
pub struct pcre2_match_context_8 {
    _opaque_data: [u8; 0],
}

/// The offsets a match fills in (`pcre2_match_data_8`).
#[repr(C)]
pub struct pcre2_match_data_8 {
    _opaque_data: [u8; 0],
}

/// The JIT matcher's stack (`pcre2_jit_stack_8`).
#[repr(C)]
pub struct pcre2_jit_stack_8 {
    _opaque_data: [u8; 0],
}

/// Custom allocators (`pcre2_general_context_8`); nphp passes null.
#[repr(C)]
pub struct pcre2_general_context_8 {
    _opaque_data: [u8; 0],
}

/// `pcre2_jit_callback_8`: returns the JIT stack to use for a match.
pub type pcre2_jit_callback_8 =
    Option<unsafe extern "C" fn(callback_data: *mut c_void) -> *mut pcre2_jit_stack_8>;

// Compile options.
pub const PCRE2_ANCHORED: u32 = 0x8000_0000;
pub const PCRE2_NO_UTF_CHECK: u32 = 0x4000_0000;
pub const PCRE2_CASELESS: u32 = 0x0000_0008;
pub const PCRE2_DOLLAR_ENDONLY: u32 = 0x0000_0010;
pub const PCRE2_DOTALL: u32 = 0x0000_0020;
pub const PCRE2_DUPNAMES: u32 = 0x0000_0040;
pub const PCRE2_EXTENDED: u32 = 0x0000_0080;
pub const PCRE2_MULTILINE: u32 = 0x0000_0400;
pub const PCRE2_NO_AUTO_CAPTURE: u32 = 0x0000_2000;
pub const PCRE2_UCP: u32 = 0x0002_0000;
pub const PCRE2_UNGREEDY: u32 = 0x0004_0000;
pub const PCRE2_UTF: u32 = 0x0008_0000;
pub const PCRE2_NEVER_BACKSLASH_C: u32 = 0x0010_0000;

// Extra compile options.
pub const PCRE2_EXTRA_CASELESS_RESTRICT: u32 = 0x0000_0080;

// Match options.
pub const PCRE2_NOTEMPTY_ATSTART: u32 = 0x0000_0008;

// JIT options.
pub const PCRE2_JIT_COMPLETE: u32 = 0x0000_0001;

// pcre2_pattern_info() requests.
pub const PCRE2_INFO_ALLOPTIONS: u32 = 0;
pub const PCRE2_INFO_CAPTURECOUNT: u32 = 4;
pub const PCRE2_INFO_NAMECOUNT: u32 = 17;
pub const PCRE2_INFO_NAMEENTRYSIZE: u32 = 18;
pub const PCRE2_INFO_NAMETABLE: u32 = 19;
pub const PCRE2_INFO_HASBACKSLASHC: u32 = 23;

// pcre2_config() requests.
pub const PCRE2_CONFIG_JIT: u32 = 1;
pub const PCRE2_CONFIG_VERSION: u32 = 11;

// Compile error codes (positive).
pub const PCRE2_ERROR_BACKSLASH_C_CALLER_DISABLED: u32 = 183;

// Match error codes (negative).
pub const PCRE2_ERROR_NOMATCH: c_int = -1;
pub const PCRE2_ERROR_UTF8_ERR1: c_int = -3;
pub const PCRE2_ERROR_UTF8_ERR21: c_int = -23;
pub const PCRE2_ERROR_BADUTFOFFSET: c_int = -36;
pub const PCRE2_ERROR_JIT_BADOPTION: c_int = -45;
pub const PCRE2_ERROR_JIT_STACKLIMIT: c_int = -46;
pub const PCRE2_ERROR_MATCHLIMIT: c_int = -47;
pub const PCRE2_ERROR_NOMEMORY: c_int = -48;
pub const PCRE2_ERROR_DEPTHLIMIT: c_int = -53;

unsafe extern "C" {
    pub fn pcre2_compile_8(
        pattern: *const u8,
        pattern_length: usize,
        compile_options: u32,
        error_code: *mut c_int,
        error_offset: *mut usize,
        compile_context: *mut pcre2_compile_context_8,
    ) -> *mut pcre2_code_8;
    pub fn pcre2_code_free_8(compiled_code: *mut pcre2_code_8);
    pub fn pcre2_compile_context_create_8(
        general_context: *mut pcre2_general_context_8,
    ) -> *mut pcre2_compile_context_8;
    pub fn pcre2_compile_context_free_8(compile_context: *mut pcre2_compile_context_8);
    pub fn pcre2_set_compile_extra_options_8(
        compile_context: *mut pcre2_compile_context_8,
        extra_options: u32,
    ) -> c_int;
    pub fn pcre2_get_error_message_8(
        error_code: c_int,
        message_buffer: *mut u8,
        buffer_length: usize,
    ) -> c_int;
    pub fn pcre2_pattern_info_8(
        compiled_code: *const pcre2_code_8,
        info_request: u32,
        info_output: *mut c_void,
    ) -> c_int;
    pub fn pcre2_config_8(config_request: u32, config_output: *mut c_void) -> c_int;

    pub fn pcre2_jit_compile_8(compiled_code: *mut pcre2_code_8, jit_options: u32) -> c_int;
    pub fn pcre2_jit_stack_create_8(
        start_size: usize,
        max_size: usize,
        general_context: *mut pcre2_general_context_8,
    ) -> *mut pcre2_jit_stack_8;
    pub fn pcre2_jit_stack_free_8(jit_stack: *mut pcre2_jit_stack_8);
    pub fn pcre2_jit_stack_assign_8(
        match_context: *mut pcre2_match_context_8,
        jit_callback: pcre2_jit_callback_8,
        callback_data: *mut c_void,
    );

    pub fn pcre2_match_context_create_8(
        general_context: *mut pcre2_general_context_8,
    ) -> *mut pcre2_match_context_8;
    pub fn pcre2_match_context_free_8(match_context: *mut pcre2_match_context_8);
    pub fn pcre2_set_match_limit_8(
        match_context: *mut pcre2_match_context_8,
        limit_value: u32,
    ) -> c_int;
    pub fn pcre2_set_depth_limit_8(
        match_context: *mut pcre2_match_context_8,
        limit_value: u32,
    ) -> c_int;

    pub fn pcre2_match_data_create_from_pattern_8(
        compiled_code: *const pcre2_code_8,
        general_context: *mut pcre2_general_context_8,
    ) -> *mut pcre2_match_data_8;
    pub fn pcre2_match_data_free_8(match_data: *mut pcre2_match_data_8);
    pub fn pcre2_get_ovector_pointer_8(match_data: *mut pcre2_match_data_8) -> *mut usize;
    pub fn pcre2_get_mark_8(match_data: *mut pcre2_match_data_8) -> *const u8;

    pub fn pcre2_match_8(
        compiled_code: *const pcre2_code_8,
        subject_pointer: *const u8,
        subject_length: usize,
        start_offset: usize,
        match_options: u32,
        match_data: *mut pcre2_match_data_8,
        match_context: *mut pcre2_match_context_8,
    ) -> c_int;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The library linked in is PHP 8.5's bundled PCRE2, with JIT where
    /// PHP has it.
    #[test]
    fn check_bundled_version() {
        let mut version_buffer = [0u8; 64];
        // SAFETY: PCRE2_CONFIG_VERSION writes at most 24 bytes, NUL included.
        let written_size = unsafe {
            pcre2_config_8(
                PCRE2_CONFIG_VERSION,
                version_buffer.as_mut_ptr().cast::<c_void>(),
            )
        };
        assert!(written_size > 0);
        let version_text = std::ffi::CStr::from_bytes_until_nul(&version_buffer)
            .expect("a NUL-terminated version")
            .to_str()
            .expect("an ASCII version");
        assert_eq!(version_text, "10.44 2024-06-07");
        let mut jit_flag: u32 = 0;
        // SAFETY: PCRE2_CONFIG_JIT writes one uint32_t.
        unsafe { pcre2_config_8(PCRE2_CONFIG_JIT, (&raw mut jit_flag).cast::<c_void>()) };
        if cfg!(target_arch = "x86_64") || cfg!(target_arch = "aarch64") {
            assert_eq!(jit_flag, 1);
        }
    }
}
