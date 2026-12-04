//! The bundled libcurl links (rustls-ffi and zlib included) and reports
//! what it was built with.

use std::ffi::CStr;

use nphp_curl_sys as curl;

fn read_c_text(text_pointer: *const std::ffi::c_char) -> String {
    if text_pointer.is_null() {
        return String::new();
    }
    // SAFETY: libcurl's version strings are static, NUL-terminated C strings.
    unsafe { CStr::from_ptr(text_pointer) }
        .to_string_lossy()
        .into_owned()
}

#[test]
fn test_version_info_lists_http_and_rustls() {
    assert!(curl::ensure_global_init());
    // SAFETY: curl_version_info() returns a pointer to static data.
    let version_info = unsafe { &*curl::curl_version_info(curl::CURLVERSION_NOW) };
    assert_eq!(read_c_text(version_info.version), "8.23.0");
    assert!(read_c_text(version_info.ssl_version).starts_with("rustls-ffi/0.15.7/"));
    assert_eq!(read_c_text(version_info.libz_version), "1.4");
    let mut protocol_names = Vec::new();
    let mut protocol_pointer = version_info.protocols;
    // SAFETY: the list ends with a null pointer.
    unsafe {
        while !(*protocol_pointer).is_null() {
            protocol_names.push(read_c_text(*protocol_pointer));
            protocol_pointer = protocol_pointer.add(1);
        }
    }
    assert_eq!(protocol_names, ["http", "https"]);
    assert_eq!(
        read_c_text(version_info.cainfo),
        "/etc/ssl/certs/ca-certificates.crt"
    );
}

#[test]
fn test_easy_handle_escapes() {
    assert!(curl::ensure_global_init());
    // SAFETY: a fresh handle, used and freed here.
    unsafe {
        let easy_handle = curl::curl_easy_init();
        assert!(!easy_handle.is_null());
        let escaped_pointer = curl::curl_easy_escape(easy_handle, c"a b&c".as_ptr(), 5);
        assert_eq!(read_c_text(escaped_pointer), "a%20b%26c");
        curl::curl_free(escaped_pointer.cast());
        curl::curl_easy_cleanup(easy_handle);
    }
}
