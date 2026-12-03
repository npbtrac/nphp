//! libzip 1.12.1, the release of <https://libzip.org/> (`libzip-1.12.1.tar.xz`,
//! checked against the SHA-256 GitHub publishes for the release asset),
//! built by `build.rs` and linked statically on the bundled zlib, so nphp
//! needs no system libzip and works the same on musl. See `README.md`.
//!
//! Only the functions and constants nphp's zip extension uses are
//! declared, with the C names and types of `zip.h`. Without a crypto
//! library only the traditional PKWARE encryption is available (WinZip
//! AES isn't).

#![allow(non_camel_case_types, non_snake_case)]

use std::ffi::{c_char, c_double, c_int, c_void};

// libzip calls zlib's deflate and inflate: link the bundled zlib.
use nphp_zlib_sys as _;

/// `LIBZIP_VERSION`.
pub const LIBZIP_VERSION: &str = "1.12.1";

pub type zip_flags_t = u32;

pub const ZIP_CREATE: c_int = 1;
pub const ZIP_EXCL: c_int = 2;
pub const ZIP_CHECKCONS: c_int = 4;
pub const ZIP_TRUNCATE: c_int = 8;
pub const ZIP_RDONLY: c_int = 16;

pub const ZIP_FL_NOCASE: zip_flags_t = 1;
pub const ZIP_FL_NODIR: zip_flags_t = 2;
pub const ZIP_FL_COMPRESSED: zip_flags_t = 4;
pub const ZIP_FL_UNCHANGED: zip_flags_t = 8;
pub const ZIP_FL_ENC_RAW: zip_flags_t = 64;
pub const ZIP_FL_OVERWRITE: zip_flags_t = 8192;

pub const ZIP_ER_OK: c_int = 0;
pub const ZIP_ER_NOENT: c_int = 9;
pub const ZIP_ER_INVAL: c_int = 18;

pub const ZIP_EM_NONE: u16 = 0;

pub const ZIP_CM_BZIP2: i32 = 12;
pub const ZIP_CM_XZ: i32 = 95;
pub const ZIP_CM_ZSTD: i32 = 93;
pub const ZIP_EM_AES_128: u16 = 0x0101;
pub const ZIP_EM_AES_192: u16 = 0x0102;
pub const ZIP_EM_AES_256: u16 = 0x0103;

/// `ZIP_STAT_*`: which fields of a [`zip_stat_t`] are valid.
pub const ZIP_STAT_NAME: u64 = 0x0001;

/// An open archive (`zip_t`).
#[repr(C)]
pub struct zip_t {
    _private: [u8; 0],
}

/// An entry opened for reading (`zip_file_t`).
#[repr(C)]
pub struct zip_file_t {
    _private: [u8; 0],
}

/// A data source (`zip_source_t`).
#[repr(C)]
pub struct zip_source_t {
    _private: [u8; 0],
}

/// `zip_error_t`: a libzip error code, the system error that goes with
/// it, and the message libzip made (freed by `zip_error_fini()`).
#[repr(C)]
pub struct zip_error_t {
    pub zip_err: c_int,
    pub sys_err: c_int,
    pub error_text: *mut c_char,
}

/// `zip_stat_t`: what `zip_stat()` and `zip_stat_index()` report.
#[repr(C)]
pub struct zip_stat_t {
    pub valid: u64,
    pub name: *const c_char,
    pub index: u64,
    pub size: u64,
    pub comp_size: u64,
    pub mtime: libc::time_t,
    pub crc: u32,
    pub comp_method: u16,
    pub encryption_method: u16,
    pub flags: u32,
}

impl zip_stat_t {
    /// A zeroed `zip_stat_t` for libzip to fill.
    pub fn create_empty() -> Self {
        zip_stat_t {
            valid: 0,
            name: std::ptr::null(),
            index: 0,
            size: 0,
            comp_size: 0,
            mtime: 0,
            crc: 0,
            comp_method: 0,
            encryption_method: 0,
            flags: 0,
        }
    }
}

pub type zip_progress_callback = Option<unsafe extern "C" fn(*mut zip_t, c_double, *mut c_void)>;
pub type zip_cancel_callback = Option<unsafe extern "C" fn(*mut zip_t, *mut c_void) -> c_int>;
pub type zip_state_free_callback = Option<unsafe extern "C" fn(*mut c_void)>;

unsafe extern "C" {
    pub fn zip_open(
        archive_path: *const c_char,
        open_flags: c_int,
        error_code: *mut c_int,
    ) -> *mut zip_t;
    pub fn zip_close(archive_pointer: *mut zip_t) -> c_int;
    pub fn zip_discard(archive_pointer: *mut zip_t);
    pub fn zip_get_error(archive_pointer: *mut zip_t) -> *mut zip_error_t;
    pub fn zip_error_clear(archive_pointer: *mut zip_t);
    pub fn zip_error_code_zip(zip_error: *const zip_error_t) -> c_int;
    pub fn zip_error_code_system(zip_error: *const zip_error_t) -> c_int;
    pub fn zip_error_init(zip_error: *mut zip_error_t);
    pub fn zip_error_fini(zip_error: *mut zip_error_t);
    pub fn zip_error_set(zip_error: *mut zip_error_t, zip_code: c_int, system_code: c_int);
    pub fn zip_error_strerror(zip_error: *mut zip_error_t) -> *const c_char;
    pub fn zip_strerror(archive_pointer: *mut zip_t) -> *const c_char;
    pub fn zip_get_num_entries(archive_pointer: *mut zip_t, entry_flags: zip_flags_t) -> i64;
    pub fn zip_get_name(
        archive_pointer: *mut zip_t,
        entry_index: u64,
        entry_flags: zip_flags_t,
    ) -> *const c_char;
    pub fn zip_name_locate(
        archive_pointer: *mut zip_t,
        entry_name: *const c_char,
        entry_flags: zip_flags_t,
    ) -> i64;
    pub fn zip_stat(
        archive_pointer: *mut zip_t,
        entry_name: *const c_char,
        entry_flags: zip_flags_t,
        stat_result: *mut zip_stat_t,
    ) -> c_int;
    pub fn zip_stat_index(
        archive_pointer: *mut zip_t,
        entry_index: u64,
        entry_flags: zip_flags_t,
        stat_result: *mut zip_stat_t,
    ) -> c_int;
    pub fn zip_fopen(
        archive_pointer: *mut zip_t,
        entry_name: *const c_char,
        entry_flags: zip_flags_t,
    ) -> *mut zip_file_t;
    pub fn zip_fopen_index(
        archive_pointer: *mut zip_t,
        entry_index: u64,
        entry_flags: zip_flags_t,
    ) -> *mut zip_file_t;
    pub fn zip_fread(entry_file: *mut zip_file_t, read_buffer: *mut c_void, byte_count: u64)
    -> i64;
    pub fn zip_fseek(entry_file: *mut zip_file_t, seek_offset: i64, seek_whence: c_int) -> i8;
    pub fn zip_ftell(entry_file: *mut zip_file_t) -> i64;
    pub fn zip_fclose(entry_file: *mut zip_file_t) -> c_int;
    pub fn zip_file_is_seekable(entry_file: *mut zip_file_t) -> c_int;
    pub fn zip_file_get_error(entry_file: *mut zip_file_t) -> *mut zip_error_t;
    pub fn zip_source_buffer(
        archive_pointer: *mut zip_t,
        buffer_data: *const c_void,
        buffer_length: u64,
        free_when_done: c_int,
    ) -> *mut zip_source_t;
    pub fn zip_source_file(
        archive_pointer: *mut zip_t,
        file_path: *const c_char,
        start_offset: u64,
        byte_length: i64,
    ) -> *mut zip_source_t;
    pub fn zip_source_filep(
        archive_pointer: *mut zip_t,
        open_file: *mut libc::FILE,
        start_offset: u64,
        byte_length: i64,
    ) -> *mut zip_source_t;
    pub fn zip_source_free(data_source: *mut zip_source_t);
    pub fn zip_file_add(
        archive_pointer: *mut zip_t,
        entry_name: *const c_char,
        data_source: *mut zip_source_t,
        entry_flags: zip_flags_t,
    ) -> i64;
    pub fn zip_file_replace(
        archive_pointer: *mut zip_t,
        entry_index: u64,
        data_source: *mut zip_source_t,
        entry_flags: zip_flags_t,
    ) -> c_int;
    pub fn zip_dir_add(
        archive_pointer: *mut zip_t,
        directory_name: *const c_char,
        entry_flags: zip_flags_t,
    ) -> i64;
    pub fn zip_delete(archive_pointer: *mut zip_t, entry_index: u64) -> c_int;
    pub fn zip_file_rename(
        archive_pointer: *mut zip_t,
        entry_index: u64,
        new_name: *const c_char,
        entry_flags: zip_flags_t,
    ) -> c_int;
    pub fn zip_unchange(archive_pointer: *mut zip_t, entry_index: u64) -> c_int;
    pub fn zip_unchange_all(archive_pointer: *mut zip_t) -> c_int;
    pub fn zip_unchange_archive(archive_pointer: *mut zip_t) -> c_int;
    pub fn zip_set_archive_comment(
        archive_pointer: *mut zip_t,
        comment_text: *const c_char,
        comment_length: u16,
    ) -> c_int;
    pub fn zip_get_archive_comment(
        archive_pointer: *mut zip_t,
        comment_length: *mut c_int,
        entry_flags: zip_flags_t,
    ) -> *const c_char;
    pub fn zip_set_archive_flag(
        archive_pointer: *mut zip_t,
        archive_flag: zip_flags_t,
        flag_value: c_int,
    ) -> c_int;
    pub fn zip_get_archive_flag(
        archive_pointer: *mut zip_t,
        archive_flag: zip_flags_t,
        entry_flags: zip_flags_t,
    ) -> c_int;
    pub fn zip_file_get_comment(
        archive_pointer: *mut zip_t,
        entry_index: u64,
        comment_length: *mut u32,
        entry_flags: zip_flags_t,
    ) -> *const c_char;
    pub fn zip_file_set_comment(
        archive_pointer: *mut zip_t,
        entry_index: u64,
        comment_text: *const c_char,
        comment_length: u16,
        entry_flags: zip_flags_t,
    ) -> c_int;
    pub fn zip_file_set_external_attributes(
        archive_pointer: *mut zip_t,
        entry_index: u64,
        entry_flags: zip_flags_t,
        operating_system: u8,
        external_attributes: u32,
    ) -> c_int;
    pub fn zip_file_get_external_attributes(
        archive_pointer: *mut zip_t,
        entry_index: u64,
        entry_flags: zip_flags_t,
        operating_system: *mut u8,
        external_attributes: *mut u32,
    ) -> c_int;
    pub fn zip_file_set_encryption(
        archive_pointer: *mut zip_t,
        entry_index: u64,
        encryption_method: u16,
        password_text: *const c_char,
    ) -> c_int;
    pub fn zip_file_set_mtime(
        archive_pointer: *mut zip_t,
        entry_index: u64,
        modify_time: libc::time_t,
        entry_flags: zip_flags_t,
    ) -> c_int;
    pub fn zip_set_file_compression(
        archive_pointer: *mut zip_t,
        entry_index: u64,
        compression_method: i32,
        compression_flags: u32,
    ) -> c_int;
    pub fn zip_set_default_password(
        archive_pointer: *mut zip_t,
        password_text: *const c_char,
    ) -> c_int;
    pub fn zip_register_progress_callback_with_state(
        archive_pointer: *mut zip_t,
        progress_precision: c_double,
        progress_callback: zip_progress_callback,
        free_state: zip_state_free_callback,
        callback_state: *mut c_void,
    ) -> c_int;
    pub fn zip_register_cancel_callback_with_state(
        archive_pointer: *mut zip_t,
        cancel_callback: zip_cancel_callback,
        free_state: zip_state_free_callback,
        callback_state: *mut c_void,
    ) -> c_int;
    pub fn zip_compression_method_supported(compression_method: i32, for_compress: c_int) -> c_int;
    pub fn zip_encryption_method_supported(encryption_method: u16, for_encode: c_int) -> c_int;
    pub fn zip_libzip_version() -> *const c_char;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    #[test]
    fn reports_bundled_version() {
        // SAFETY: zip_libzip_version returns a static string.
        let version_text = unsafe { CStr::from_ptr(zip_libzip_version()) };
        assert_eq!(version_text.to_bytes(), LIBZIP_VERSION.as_bytes());
    }

    #[test]
    fn writes_and_reads_archive_file() {
        let temp_folder = std::env::temp_dir().join(format!("nphp_libzip_{}", std::process::id()));
        std::fs::create_dir_all(&temp_folder).expect("temp folder");
        let archive_path = temp_folder.join("probe_test.zip");
        let path_text =
            std::ffi::CString::new(archive_path.to_string_lossy().as_bytes()).expect("no NUL");
        let content_bytes = b"hello zip hello zip hello zip";
        let mut error_code: c_int = 0;
        // SAFETY: plain libzip calls on an archive this test owns; the
        // buffer outlives zip_close.
        unsafe {
            let archive_pointer = zip_open(
                path_text.as_ptr(),
                ZIP_CREATE | ZIP_TRUNCATE,
                &mut error_code,
            );
            assert!(!archive_pointer.is_null());
            let data_source = zip_source_buffer(
                archive_pointer,
                content_bytes.as_ptr().cast(),
                content_bytes.len() as u64,
                0,
            );
            assert!(zip_file_add(archive_pointer, c"probe.txt".as_ptr(), data_source, 0) == 0);
            assert_eq!(zip_close(archive_pointer), 0);
            let archive_pointer = zip_open(path_text.as_ptr(), ZIP_CHECKCONS, &mut error_code);
            assert!(!archive_pointer.is_null());
            let entry_file = zip_fopen(archive_pointer, c"probe.txt".as_ptr(), 0);
            assert!(!entry_file.is_null());
            let mut read_buffer = [0u8; 64];
            let read_count = zip_fread(entry_file, read_buffer.as_mut_ptr().cast(), 64);
            assert_eq!(&read_buffer[..read_count as usize], content_bytes);
            zip_fclose(entry_file);
            zip_discard(archive_pointer);
        }
        let _ = std::fs::remove_dir_all(&temp_folder);
    }
}
