//! The extension's process-wide state, as php-src keeps it in its module
//! globals: OpenSSL set up once (`PHP_MINIT`/`PHP_GINIT`), the library
//! contexts, the default `openssl.cnf`, and the ring of OpenSSL errors
//! `openssl_error_string()` reads.

use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString, c_int, c_ulong};
use std::sync::OnceLock;

use nphp_ext_api::{NativeContext, NativeError};
use nphp_openssl_sys as ssl;

/// php-src's `PHP_OPENSSL_ERR_BUFFER_SIZE`.
const ERROR_BUFFER_SIZE: usize = 16;

/// What OpenSSL setup made once for the process.
struct LibraryState {
    /// `OSSL_LIB_CTX_get0_global_default()`.
    default_context_address: usize,
    /// The extension's own context (`openssl.libctx=custom`), or the
    /// default one when it couldn't be made.
    custom_context_address: usize,
    /// php-src's `default_ssl_conf_filename`.
    config_file_name: CString,
}

static LIBRARY_STATE: OnceLock<LibraryState> = OnceLock::new();

/// php-src's `struct php_openssl_errors`: a ring of error codes.
#[derive(Clone, Copy)]
struct ErrorRing {
    buffer_items: [c_ulong; ERROR_BUFFER_SIZE],
    top_index: usize,
    bottom_index: usize,
}

#[derive(Default)]
struct ErrorState {
    /// `OPENSSL_G(errors)`, made the first time an error is stored.
    error_ring: Option<ErrorRing>,
    /// `OPENSSL_G(errors_mark)`.
    marked_ring: Option<ErrorRing>,
}

thread_local! {
    static ERROR_STATE: RefCell<ErrorState> = RefCell::new(ErrorState::default());
    /// Whether the running function left an exception for after it
    /// (php-src's `EG(exception)` set while the function goes on).
    static HAS_PENDING_ERROR: Cell<bool> = const { Cell::new(false) };
}

/// Starts a function of the extension: OpenSSL is set up, and no
/// exception is pending yet.
pub(crate) fn ensure_library_ready() {
    HAS_PENDING_ERROR.with(|pending_flag| pending_flag.set(false));
    initialize_library();
}

/// Keeps an exception to throw when the function returns, as php-src's
/// helpers do when they throw and return NULL to a caller that goes on.
pub(crate) fn keep_pending_error(
    native_context: &mut dyn NativeContext,
    native_error: NativeError,
) {
    HAS_PENDING_ERROR.with(|pending_flag| pending_flag.set(true));
    native_context.keep_pending_error(native_error);
}

/// php-src's `EG(exception)` check: whether an exception is pending.
pub(crate) fn has_pending_error() -> bool {
    HAS_PENDING_ERROR.with(Cell::get)
}

/// Sets OpenSSL up the way php-src's `PHP_MINIT(openssl)` and
/// `PHP_GINIT(openssl)` do, the first time a function needs it.
fn initialize_library() {
    LIBRARY_STATE.get_or_init(|| {
        // SAFETY: plain OpenSSL calls; OPENSSL_init_ssl() in php-src loads
        // the configuration and registers every cipher and digest name.
        unsafe {
            ssl::OPENSSL_init_crypto(
                ssl::OPENSSL_INIT_LOAD_CONFIG
                    | ssl::OPENSSL_INIT_ADD_ALL_CIPHERS
                    | ssl::OPENSSL_INIT_ADD_ALL_DIGESTS,
                std::ptr::null(),
            );
        }
        let config_file_name = std::env::var_os("OPENSSL_CONF")
            .or_else(|| std::env::var_os("SSLEAY_CONF"))
            .map(|config_path| {
                use std::os::unix::ffi::OsStrExt;
                CString::new(config_path.as_bytes()).unwrap_or_default()
            })
            .unwrap_or_else(|| {
                // SAFETY: a static string of OpenSSL's.
                let area_text = unsafe { CStr::from_ptr(ssl::X509_get_default_cert_area()) };
                let mut path_bytes = area_text.to_bytes().to_vec();
                path_bytes.extend_from_slice(b"/openssl.cnf");
                CString::new(path_bytes).unwrap_or_default()
            });
        // SAFETY: plain OpenSSL calls.
        let (default_context, custom_context) = unsafe {
            let default_context = ssl::OSSL_LIB_CTX_get0_global_default();
            let custom_context = ssl::OSSL_LIB_CTX_new();
            if !custom_context.is_null() {
                ssl::CONF_modules_load_file_ex(
                    custom_context,
                    std::ptr::null(),
                    std::ptr::null(),
                    ssl::CONF_MFLAGS_DEFAULT_SECTION
                        | ssl::CONF_MFLAGS_IGNORE_MISSING_FILE
                        | ssl::CONF_MFLAGS_IGNORE_RETURN_CODES,
                );
            }
            (default_context, custom_context)
        };
        LibraryState {
            default_context_address: default_context as usize,
            custom_context_address: if custom_context.is_null() {
                default_context as usize
            } else {
                custom_context as usize
            },
            config_file_name,
        }
    });
}

/// `PHP_OPENSSL_LIBCTX`: the context `openssl.libctx` picks.
pub(crate) fn get_library_context(native_context: &dyn NativeContext) -> *mut ssl::OSSL_LIB_CTX {
    initialize_library();
    let Some(library_state) = LIBRARY_STATE.get() else {
        return std::ptr::null_mut();
    };
    let is_default = native_context
        .read_ini_value("openssl.libctx")
        .is_some_and(|setting_value| setting_value.get_byte_slice() == b"default");
    if is_default {
        library_state.default_context_address as *mut ssl::OSSL_LIB_CTX
    } else {
        library_state.custom_context_address as *mut ssl::OSSL_LIB_CTX
    }
}

/// php-src's `php_openssl_get_conf_filename()`.
pub(crate) fn get_config_file_name() -> CString {
    initialize_library();
    LIBRARY_STATE
        .get()
        .map(|library_state| library_state.config_file_name.clone())
        .unwrap_or_default()
}

/// php-src's `php_openssl_store_errors()`: moves OpenSSL's error queue
/// into the ring.
pub(crate) fn store_errors() {
    // SAFETY: plain OpenSSL call. php-src keeps the code in an `int`, so a
    // system error (bit 31) is stored sign-extended, as there.
    let mut error_code = unsafe { ssl::ERR_get_error() } as c_int;
    if error_code == 0 {
        return;
    }
    ERROR_STATE.with(|error_state| {
        let mut error_state = error_state.borrow_mut();
        let error_ring = error_state.error_ring.get_or_insert(ErrorRing {
            buffer_items: [0; ERROR_BUFFER_SIZE],
            top_index: 0,
            bottom_index: 0,
        });
        while error_code != 0 {
            error_ring.top_index = (error_ring.top_index + 1) % ERROR_BUFFER_SIZE;
            if error_ring.top_index == error_ring.bottom_index {
                error_ring.bottom_index = (error_ring.bottom_index + 1) % ERROR_BUFFER_SIZE;
            }
            error_ring.buffer_items[error_ring.top_index] =
                error_code as std::ffi::c_long as c_ulong;
            // SAFETY: plain OpenSSL call.
            error_code = unsafe { ssl::ERR_get_error() } as c_int;
        }
    });
}

/// php-src's `php_openssl_errors_set_mark()`.
pub(crate) fn set_error_mark() {
    ERROR_STATE.with(|error_state| {
        let mut error_state = error_state.borrow_mut();
        if let Some(error_ring) = error_state.error_ring {
            error_state.marked_ring = Some(error_ring);
        }
    });
}

/// php-src's `php_openssl_errors_restore_mark()`.
pub(crate) fn restore_error_mark() {
    ERROR_STATE.with(|error_state| {
        let mut error_state = error_state.borrow_mut();
        let marked_ring = error_state.marked_ring;
        if let Some(error_ring) = error_state.error_ring.as_mut() {
            match marked_ring {
                Some(marked_ring) => *error_ring = marked_ring,
                None => {
                    error_ring.top_index = 0;
                    error_ring.bottom_index = 0;
                }
            }
        }
    });
}

/// `openssl_error_string()`'s next message, oldest first; `None` when the
/// ring is empty.
pub(crate) fn take_error_text() -> Option<Vec<u8>> {
    store_errors();
    let error_code = ERROR_STATE.with(|error_state| {
        let mut error_state = error_state.borrow_mut();
        let error_ring = error_state.error_ring.as_mut()?;
        if error_ring.top_index == error_ring.bottom_index {
            return None;
        }
        error_ring.bottom_index = (error_ring.bottom_index + 1) % ERROR_BUFFER_SIZE;
        Some(error_ring.buffer_items[error_ring.bottom_index])
    })?;
    if error_code == 0 {
        return None;
    }
    let mut text_buffer = [0u8; 256];
    // SAFETY: the buffer is 256 bytes, as php-src's.
    unsafe {
        ssl::ERR_error_string_n(
            error_code,
            text_buffer.as_mut_ptr().cast(),
            text_buffer.len(),
        );
    }
    let text_end = text_buffer
        .iter()
        .position(|text_byte| *text_byte == 0)
        .unwrap_or(text_buffer.len());
    Some(text_buffer[..text_end].to_vec())
}
