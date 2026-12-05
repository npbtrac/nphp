//! The C library's locale, put back after each request.

static START_LOCALE: std::sync::OnceLock<std::ffi::CString> = std::sync::OnceLock::new();

/// Notes the locale the server starts with (PHP's: `LC_CTYPE` is
/// `C.UTF-8`, the rest `C`), before the workers start.
pub fn remember_start_locale() {
    // SAFETY: the locale names are NUL-terminated; setlocale() with a null
    // name only reads.
    unsafe {
        if libc::setlocale(libc::LC_CTYPE, c"C.UTF-8".as_ptr()).is_null() {
            libc::setlocale(libc::LC_CTYPE, c"C".as_ptr());
        }
        let locale_pointer = libc::setlocale(libc::LC_ALL, std::ptr::null());
        if !locale_pointer.is_null() {
            let _ = START_LOCALE.set(std::ffi::CStr::from_ptr(locale_pointer).to_owned());
        }
    }
}

/// php-src's `basic_functions` request shutdown: a locale a script set
/// with `setlocale()` is undone. The C library's locale belongs to the
/// process, so while one request has changed it, requests running at the
/// same time on other workers see it too (nphp's own string functions
/// don't depend on it).
pub fn restore_start_locale() {
    let Some(start_locale) = START_LOCALE.get() else {
        return;
    };
    // SAFETY: as above.
    unsafe {
        let locale_pointer = libc::setlocale(libc::LC_ALL, std::ptr::null());
        if locale_pointer.is_null()
            || std::ffi::CStr::from_ptr(locale_pointer) != start_locale.as_c_str()
        {
            libc::setlocale(libc::LC_ALL, start_locale.as_ptr());
        }
    }
}
