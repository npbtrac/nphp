//! libcurl 8.23.0, the release of <https://curl.se/> (`curl-8.23.0.tar.gz`,
//! checked against its published SHA-256 and Daniel Stenberg's signature),
//! built by `build.rs` and linked statically, with only HTTP and HTTPS.
//! TLS goes through curl's rustls backend on the `rustls-ffi` crate (with
//! the `ring` crypto provider), linked into the same binary, so nphp needs
//! no system libcurl, OpenSSL or CMake and builds the same for musl.
//!
//! Only the functions, types and constants nphp uses are declared, with
//! the C names and types of `curl/curl.h` and `curl/multi.h`. The option
//! and info numbers PHP exposes are in the curl extension; the ones here
//! are those it sets itself. To update libcurl, replace `curl/` with the
//! same files of a newer release, check `config/curl_config.h` against
//! that release's `configure`, and the rustls-ffi version curl's
//! `docs/RUSTLS.md` asks for.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_double, c_int, c_long, c_uint, c_void};
use std::sync::OnceLock;

// rustls-ffi's C functions are Rust code: naming the crate links it, so
// libcurl's rustls backend finds them.
use rustls_ffi as _;
// libcurl's Content-Encoding support calls the bundled zlib.
use nphp_zlib_sys as _;

/// An easy handle (`CURL`).
#[repr(C)]
pub struct CURL {
    _private_field: [u8; 0],
}

/// A multi handle (`CURLM`).
#[repr(C)]
pub struct CURLM {
    _private_field: [u8; 0],
}

/// A share handle (`CURLSH`).
#[repr(C)]
pub struct CURLSH {
    _private_field: [u8; 0],
}

/// A MIME structure (`curl_mime`).
#[repr(C)]
pub struct curl_mime {
    _private_field: [u8; 0],
}

/// A part of a MIME structure (`curl_mimepart`).
#[repr(C)]
pub struct curl_mimepart {
    _private_field: [u8; 0],
}

/// The headers of a server push (`struct curl_pushheaders`).
#[repr(C)]
pub struct curl_pushheaders {
    _private_field: [u8; 0],
}

/// `struct curl_slist`.
#[repr(C)]
pub struct curl_slist {
    pub data: *mut c_char,
    pub next: *mut curl_slist,
}

/// `struct curl_certinfo`.
#[repr(C)]
pub struct curl_certinfo {
    pub num_of_certs: c_int,
    pub certinfo: *mut *mut curl_slist,
}

/// `struct curl_blob`.
#[repr(C)]
pub struct curl_blob {
    pub data: *mut c_void,
    pub len: usize,
    pub flags: c_uint,
}

/// `struct CURLMsg`: `data` is a union of a pointer and a `CURLcode`.
#[repr(C)]
pub struct CURLMsg {
    pub msg: c_int,
    pub easy_handle: *mut CURL,
    pub data: CURLMsgData,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union CURLMsgData {
    pub whatever: *mut c_void,
    pub result: c_int,
}

/// `struct curl_version_info_data`, as of `CURLVERSION_TWELFTH`.
#[repr(C)]
pub struct curl_version_info_data {
    pub age: c_int,
    pub version: *const c_char,
    pub version_num: c_uint,
    pub host: *const c_char,
    pub features: c_int,
    pub ssl_version: *const c_char,
    pub ssl_version_num: c_long,
    pub libz_version: *const c_char,
    pub protocols: *const *const c_char,
    pub ares: *const c_char,
    pub ares_num: c_int,
    pub libidn: *const c_char,
    pub iconv_ver_num: c_int,
    pub libssh_version: *const c_char,
    pub brotli_ver_num: c_uint,
    pub brotli_version: *const c_char,
    pub nghttp2_ver_num: c_uint,
    pub nghttp2_version: *const c_char,
    pub quic_version: *const c_char,
    pub cainfo: *const c_char,
    pub capath: *const c_char,
    pub zstd_ver_num: c_uint,
    pub zstd_version: *const c_char,
    pub hyper_version: *const c_char,
    pub gsasl_version: *const c_char,
    pub feature_names: *const *const c_char,
    pub rtmp_version: *const c_char,
}

pub type curl_off_t = i64;

/// `curl_write_callback` (also the header callback's type).
pub type curl_write_callback =
    unsafe extern "C" fn(*mut c_char, usize, usize, *mut c_void) -> usize;
/// `curl_read_callback`.
pub type curl_read_callback = unsafe extern "C" fn(*mut c_char, usize, usize, *mut c_void) -> usize;
/// `curl_progress_callback`.
pub type curl_progress_callback =
    unsafe extern "C" fn(*mut c_void, c_double, c_double, c_double, c_double) -> c_int;
/// `curl_xferinfo_callback`.
pub type curl_xferinfo_callback =
    unsafe extern "C" fn(*mut c_void, curl_off_t, curl_off_t, curl_off_t, curl_off_t) -> c_int;
/// `curl_debug_callback`.
pub type curl_debug_callback =
    unsafe extern "C" fn(*mut CURL, c_int, *mut c_char, usize, *mut c_void) -> c_int;
/// `curl_prereq_callback`.
pub type curl_prereq_callback =
    unsafe extern "C" fn(*mut c_void, *mut c_char, *mut c_char, c_int, c_int) -> c_int;
/// `curl_fnmatch_callback`.
pub type curl_fnmatch_callback =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
/// `curl_seek_callback`.
pub type curl_seek_callback = unsafe extern "C" fn(*mut c_void, curl_off_t, c_int) -> c_int;
/// `curl_free_callback`.
pub type curl_free_callback = unsafe extern "C" fn(*mut c_void);
/// `curl_push_callback`.
pub type curl_push_callback =
    unsafe extern "C" fn(*mut CURL, *mut CURL, usize, *mut curl_pushheaders, *mut c_void) -> c_int;

pub const CURLE_OK: c_int = 0;
pub const CURLE_UNKNOWN_OPTION: c_int = 48;
pub const CURLE_OUT_OF_MEMORY: c_int = 27;
pub const CURLM_OK: c_int = 0;
pub const CURLM_UNKNOWN_OPTION: c_int = 6;
pub const CURLSHE_OK: c_int = 0;
pub const CURLSHE_BAD_OPTION: c_int = 1;
pub const CURL_ERROR_SIZE: usize = 256;
pub const CURL_GLOBAL_DEFAULT: c_long = 3;
pub const CURL_BLOB_COPY: c_uint = 1;
pub const CURL_READFUNC_ABORT: usize = 0x1000_0000;
pub const CURL_WRITEFUNC_ERROR: usize = 0xFFFF_FFFF;
pub const CURL_SEEKFUNC_OK: c_int = 0;
pub const CURL_SEEKFUNC_CANTSEEK: c_int = 2;
pub const CURL_PUSH_OK: c_int = 0;
pub const CURL_PUSH_DENY: c_int = 1;
pub const CURLVERSION_NOW: c_int = 11;

/// `CURLOPTTYPE_*`: an option's number is its type plus its index.
pub const CURLOPTTYPE_LONG: c_int = 0;
pub const CURLOPTTYPE_OBJECTPOINT: c_int = 10000;
pub const CURLOPTTYPE_FUNCTIONPOINT: c_int = 20000;
pub const CURLOPTTYPE_OFF_T: c_int = 30000;
pub const CURLOPTTYPE_BLOB: c_int = 40000;

/// The options PHP's curl extension sets itself.
pub const CURLOPT_WRITEDATA: c_int = 10001;
pub const CURLOPT_URL: c_int = 10002;
pub const CURLOPT_READDATA: c_int = 10009;
pub const CURLOPT_ERRORBUFFER: c_int = 10010;
pub const CURLOPT_WRITEFUNCTION: c_int = 20011;
pub const CURLOPT_READFUNCTION: c_int = 20012;
pub const CURLOPT_POSTFIELDS: c_int = 10015;
pub const CURLOPT_HEADERDATA: c_int = 10029;
pub const CURLOPT_STDERR: c_int = 10037;
pub const CURLOPT_VERBOSE: c_int = 41;
pub const CURLOPT_NOPROGRESS: c_int = 43;
pub const CURLOPT_PROGRESSFUNCTION: c_int = 20056;
pub const CURLOPT_XFERINFODATA: c_int = 10057;
pub const CURLOPT_POSTFIELDSIZE: c_int = 60;
pub const CURLOPT_CAINFO: c_int = 10065;
pub const CURLOPT_MAXREDIRS: c_int = 68;
pub const CURLOPT_HEADERFUNCTION: c_int = 20079;
pub const CURLOPT_DNS_CACHE_TIMEOUT: c_int = 92;
pub const CURLOPT_DEBUGFUNCTION: c_int = 20094;
pub const CURLOPT_DEBUGDATA: c_int = 10095;
pub const CURLOPT_SHARE: c_int = 10100;
pub const CURLOPT_COPYPOSTFIELDS: c_int = 10165;
pub const CURLOPT_FNMATCH_FUNCTION: c_int = 20200;
pub const CURLOPT_FNMATCH_DATA: c_int = 10202;
pub const CURLOPT_XFERINFOFUNCTION: c_int = 20219;
pub const CURLOPT_MIMEPOST: c_int = 10269;
pub const CURLOPT_PREREQFUNCTION: c_int = 20312;
pub const CURLOPT_PREREQDATA: c_int = 10313;
pub const CURLOPT_SSH_HOSTKEYFUNCTION: c_int = 20316;
pub const CURLOPT_SSH_HOSTKEYDATA: c_int = 10317;
pub const CURLMOPT_PUSHFUNCTION: c_int = 20014;
pub const CURLMOPT_PUSHDATA: c_int = 10015;
pub const CURLSHOPT_SHARE: c_int = 1;

/// `curl_infotype`'s `CURLINFO_HEADER_OUT`.
pub const CURLINFO_HEADER_OUT: c_int = 2;

/// `CURLINFO_*` types (`CURLINFO_TYPEMASK` bits) and the infos PHP reads.
pub const CURLINFO_STRING: c_int = 0x10_0000;
pub const CURLINFO_LONG: c_int = 0x20_0000;
pub const CURLINFO_DOUBLE: c_int = 0x30_0000;
pub const CURLINFO_SLIST: c_int = 0x40_0000;
pub const CURLINFO_PTR: c_int = 0x40_0000;
pub const CURLINFO_SOCKET: c_int = 0x50_0000;
pub const CURLINFO_OFF_T: c_int = 0x60_0000;
pub const CURLINFO_TYPEMASK: c_int = 0xf0_0000;

unsafe extern "C" {
    pub fn curl_global_init(flags: c_long) -> c_int;
    pub fn curl_version_info(age: c_int) -> *mut curl_version_info_data;
    pub fn curl_free(pointer: *mut c_void);

    pub fn curl_easy_init() -> *mut CURL;
    pub fn curl_easy_cleanup(curl: *mut CURL);
    pub fn curl_easy_setopt(curl: *mut CURL, option: c_int, ...) -> c_int;
    pub fn curl_easy_getinfo(curl: *mut CURL, info: c_int, ...) -> c_int;
    pub fn curl_easy_perform(curl: *mut CURL) -> c_int;
    pub fn curl_easy_duphandle(curl: *mut CURL) -> *mut CURL;
    pub fn curl_easy_reset(curl: *mut CURL);
    pub fn curl_easy_strerror(code: c_int) -> *const c_char;
    pub fn curl_easy_escape(curl: *mut CURL, string: *const c_char, length: c_int) -> *mut c_char;
    pub fn curl_easy_unescape(
        curl: *mut CURL,
        string: *const c_char,
        length: c_int,
        out_length: *mut c_int,
    ) -> *mut c_char;
    pub fn curl_easy_pause(curl: *mut CURL, bitmask: c_int) -> c_int;
    pub fn curl_easy_upkeep(curl: *mut CURL) -> c_int;

    pub fn curl_slist_append(list: *mut curl_slist, string: *const c_char) -> *mut curl_slist;
    pub fn curl_slist_free_all(list: *mut curl_slist);

    pub fn curl_mime_init(easy: *mut CURL) -> *mut curl_mime;
    pub fn curl_mime_free(mime: *mut curl_mime);
    pub fn curl_mime_addpart(mime: *mut curl_mime) -> *mut curl_mimepart;
    pub fn curl_mime_name(part: *mut curl_mimepart, name: *const c_char) -> c_int;
    pub fn curl_mime_filename(part: *mut curl_mimepart, filename: *const c_char) -> c_int;
    pub fn curl_mime_type(part: *mut curl_mimepart, mimetype: *const c_char) -> c_int;
    pub fn curl_mime_data(part: *mut curl_mimepart, data: *const c_char, datasize: usize) -> c_int;
    pub fn curl_mime_data_cb(
        part: *mut curl_mimepart,
        datasize: curl_off_t,
        readfunc: Option<curl_read_callback>,
        seekfunc: Option<curl_seek_callback>,
        freefunc: Option<curl_free_callback>,
        arg: *mut c_void,
    ) -> c_int;

    pub fn curl_multi_init() -> *mut CURLM;
    pub fn curl_multi_cleanup(multi: *mut CURLM) -> c_int;
    pub fn curl_multi_add_handle(multi: *mut CURLM, easy: *mut CURL) -> c_int;
    pub fn curl_multi_remove_handle(multi: *mut CURLM, easy: *mut CURL) -> c_int;
    pub fn curl_multi_perform(multi: *mut CURLM, running_handles: *mut c_int) -> c_int;
    pub fn curl_multi_wait(
        multi: *mut CURLM,
        extra_fds: *mut c_void,
        extra_nfds: c_uint,
        timeout_ms: c_int,
        numfds: *mut c_int,
    ) -> c_int;
    pub fn curl_multi_info_read(multi: *mut CURLM, msgs_in_queue: *mut c_int) -> *mut CURLMsg;
    pub fn curl_multi_setopt(multi: *mut CURLM, option: c_int, ...) -> c_int;
    pub fn curl_multi_strerror(code: c_int) -> *const c_char;
    pub fn curl_pushheader_bynum(headers: *mut curl_pushheaders, num: usize) -> *mut c_char;

    pub fn curl_share_init() -> *mut CURLSH;
    pub fn curl_share_cleanup(share: *mut CURLSH) -> c_int;
    pub fn curl_share_setopt(share: *mut CURLSH, option: c_int, ...) -> c_int;
    pub fn curl_share_strerror(code: c_int) -> *const c_char;
}

static GLOBAL_INIT_CODE: OnceLock<c_int> = OnceLock::new();

/// `curl_global_init(CURL_GLOBAL_DEFAULT)` once per process, as PHP's
/// `MINIT` does; true when libcurl is ready.
pub fn ensure_global_init() -> bool {
    // SAFETY: runs once, before any other libcurl call of nphp's.
    *GLOBAL_INIT_CODE.get_or_init(|| unsafe { curl_global_init(CURL_GLOBAL_DEFAULT) }) == CURLE_OK
}
