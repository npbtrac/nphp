//! Bindings to the vendored ICU4C 79.1 (`icu-79.1/`), built statically by
//! `build.rs`, with its full data compiled into the binary.
//!
//! Call [`load_icu_data`] before any other ICU function: it hands ICU the
//! data file `icu-79.1/data/icudt79l.dat` (little-endian; every target nphp
//! builds for is little-endian).

#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals)]
#![allow(clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_void};
use std::sync::Once;

pub type UChar = u16;
pub type UChar32 = i32;
pub type UBool = i8;
pub type UErrorCode = c_int;

pub const U_ZERO_ERROR: UErrorCode = 0;
pub const U_BUFFER_OVERFLOW_ERROR: UErrorCode = 15;
pub const U_STRING_NOT_TERMINATED_WARNING: UErrorCode = -124;

/// `U_ICU_VERSION`.
pub const ICU_VERSION_TEXT: &str = "79.1";
/// The data version of `icudt79l.dat` (`U_ICU_DATA_VERSION`).
pub const ICU_DATA_VERSION_TEXT: &str = "79.1";
/// The Unicode version ICU 79 implements (`U_UNICODE_VERSION`).
pub const UNICODE_VERSION_TEXT: &str = "18.0";

/// Whether `error_code` is a failure (`U_FAILURE`); warnings are negative.
pub fn is_icu_failure(error_code: UErrorCode) -> bool {
    error_code > U_ZERO_ERROR
}

/// ICU's data must stay put and be 16-byte aligned.
#[repr(C, align(16))]
struct AlignedDataBlob<const BLOB_LENGTH: usize>([u8; BLOB_LENGTH]);

const ICU_DATA_LENGTH: usize = include_bytes!("../icu-79.1/data/icudt79l.dat").len();
static ICU_DATA_BLOB: AlignedDataBlob<ICU_DATA_LENGTH> =
    AlignedDataBlob(*include_bytes!("../icu-79.1/data/icudt79l.dat"));
static ICU_DATA_LOAD: Once = Once::new();

/// Hands ICU its data, once per process. Safe to call from every entry
/// point.
pub fn load_icu_data() {
    ICU_DATA_LOAD.call_once(|| {
        let mut error_code = U_ZERO_ERROR;
        // SAFETY: the blob is a static, aligned, valid ICU common data file.
        unsafe {
            udata_setCommonData(ICU_DATA_BLOB.0.as_ptr().cast(), &mut error_code);
        }
    });
}

unsafe extern "C" {
    pub fn udata_setCommonData(data_pointer: *const c_void, error_code: *mut UErrorCode);
    pub fn u_errorName(error_code: UErrorCode) -> *const c_char;
}
