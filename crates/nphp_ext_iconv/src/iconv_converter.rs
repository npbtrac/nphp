//! A safe handle on the C library's `iconv(3)`, the converter php-src's
//! iconv extension is built on (glibc's in the reference PHP), and the
//! errors of php-src's `php_iconv_err_t`.

use std::ffi::CString;
use std::sync::OnceLock;

/// php-src's `ICONV_UCS4_ENCODING` (`GENERIC_SUPERSET_NAME`): text is
/// counted and searched in this encoding, 4 bytes a character.
pub(crate) const UCS4_ENCODING: &[u8] = b"UCS-4LE";
/// php-src's `GENERIC_SUPERSET_NBYTES`.
pub(crate) const UCS4_UNIT_SIZE: usize = 4;
/// php-src's `ICONV_ASCII_ENCODING`.
pub(crate) const ASCII_ENCODING: &[u8] = b"ASCII";

/// What went wrong, as php-src's `php_iconv_err_t`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IconvError {
    /// `PHP_ICONV_ERR_CONVERTER`: `iconv_open()` failed for another
    /// reason than an unknown encoding.
    OpenFailure,
    /// `PHP_ICONV_ERR_WRONG_CHARSET`: `iconv_open()` doesn't know the
    /// conversion.
    WrongCharset,
    /// `PHP_ICONV_ERR_TOO_BIG`.
    BufferTooBig,
    /// `PHP_ICONV_ERR_ILLEGAL_SEQ`: `EILSEQ`.
    IllegalSequence,
    /// `PHP_ICONV_ERR_ILLEGAL_CHAR`: `EINVAL`, a character cut short at
    /// the end of the input.
    IncompleteCharacter,
    /// `PHP_ICONV_ERR_UNKNOWN`, with the `errno` PHP shows.
    UnknownFailure(i32),
    /// `PHP_ICONV_ERR_MALFORMED`.
    MalformedText,
    /// `PHP_ICONV_ERR_OUT_BY_BOUNDS`.
    OffsetOutside,
}

impl IconvError {
    /// php-src's mapping of a conversion's `errno` (other than `E2BIG`).
    pub(crate) fn map_conversion_errno(errno_value: i32) -> Self {
        match errno_value {
            libc::EINVAL => Self::IncompleteCharacter,
            libc::EILSEQ => Self::IllegalSequence,
            _ => Self::UnknownFailure(errno_value),
        }
    }
}

/// An open `iconv_t`, closed when dropped.
pub(crate) struct IconvConverter {
    converter_handle: libc::iconv_t,
}

impl IconvConverter {
    /// `iconv_open(to, from)`: `EINVAL` is an unknown conversion
    /// (`WrongCharset`), anything else `OpenFailure`. A name stops at its
    /// first NUL byte, as the C string PHP passes does.
    pub(crate) fn open_converter(
        target_charset: &[u8],
        source_charset: &[u8],
    ) -> Result<Self, IconvError> {
        // glibc's `//TRANSLIT` follows LC_CTYPE, which PHP sets at startup.
        nphp_ext_standard::prepare_ctype_locale();
        let target_text = make_charset_text(target_charset);
        let source_text = make_charset_text(source_charset);
        // SAFETY: both are NUL-terminated strings that outlive the call.
        let converter_handle =
            unsafe { libc::iconv_open(target_text.as_ptr(), source_text.as_ptr()) };
        if converter_handle as isize == -1 {
            return Err(if read_errno_value() == libc::EINVAL {
                IconvError::WrongCharset
            } else {
                IconvError::OpenFailure
            });
        }
        Ok(Self { converter_handle })
    }

    /// One `iconv()` call with `out_left` set to `room_size`: converts
    /// from `input_bytes` (advanced past what was read), or, with `None`,
    /// writes the shift sequence that ends the output. What it writes is
    /// appended to `output_bytes`, also when it fails. `Ok` with iconv's
    /// count, or `Err` with `errno`.
    pub(crate) fn convert_into(
        &mut self,
        input_bytes: Option<&mut &[u8]>,
        output_bytes: &mut Vec<u8>,
        room_size: usize,
    ) -> Result<usize, i32> {
        if output_bytes.try_reserve(room_size).is_err() {
            return Err(libc::ENOMEM);
        }
        let start_length = output_bytes.len();
        // SAFETY: the reservation above leaves `room_size` writable bytes
        // after the current length; iconv writes at most `out_left` bytes
        // and moves `out_pointer` past them.
        let mut out_pointer =
            unsafe { output_bytes.as_mut_ptr().add(start_length) }.cast::<libc::c_char>();
        let mut out_left = room_size;
        let conversion_result = match input_bytes {
            Some(input_slice) => {
                let mut in_pointer = input_slice.as_ptr().cast::<libc::c_char>().cast_mut();
                let mut in_left = input_slice.len();
                // SAFETY: iconv only reads `in_left` bytes from `in_pointer`
                // (the input is never written through it).
                let call_result = unsafe {
                    libc::iconv(
                        self.converter_handle,
                        &mut in_pointer,
                        &mut in_left,
                        &mut out_pointer,
                        &mut out_left,
                    )
                };
                let read_count = input_slice.len() - in_left;
                *input_slice = &input_slice[read_count..];
                call_result
            }
            // SAFETY: a NULL input asks iconv to write the closing shift
            // sequence into the output room.
            None => unsafe {
                libc::iconv(
                    self.converter_handle,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &mut out_pointer,
                    &mut out_left,
                )
            },
        };
        let errno_value = read_errno_value();
        // SAFETY: iconv wrote `room_size - out_left` bytes after the old
        // length.
        unsafe { output_bytes.set_len(start_length + room_size - out_left) };
        if conversion_result == usize::MAX {
            Err(errno_value)
        } else {
            Ok(conversion_result)
        }
    }

    /// `iconv(cd, NULL, NULL, NULL, NULL)`: back to the initial shift state.
    pub(crate) fn reset_state(&mut self) -> Result<(), i32> {
        // SAFETY: all-NULL arguments only reset the converter's state.
        let call_result = unsafe {
            libc::iconv(
                self.converter_handle,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if call_result == usize::MAX {
            Err(read_errno_value())
        } else {
            Ok(())
        }
    }
}

impl Drop for IconvConverter {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful iconv_open() and is
        // closed only here.
        unsafe { libc::iconv_close(self.converter_handle) };
    }
}

/// php-src's `ICONV_BROKEN_IGNORE`, which its `config.m4` sets when
/// `//IGNORE` makes `iconv()` fail at the end even though it skipped the
/// bad bytes (glibc does): the same test, run once.
pub(crate) fn is_ignore_broken() -> bool {
    static IGNORE_BROKEN: OnceLock<bool> = OnceLock::new();
    *IGNORE_BROKEN.get_or_init(|| {
        let Ok(mut probe_converter) = IconvConverter::open_converter(b"UTF-8//IGNORE", b"UTF-8")
        else {
            return true;
        };
        let mut input_slice: &[u8] = b"\xC3\xC3\xC3\xB8";
        let mut output_bytes = Vec::new();
        probe_converter
            .convert_into(Some(&mut input_slice), &mut output_bytes, 4096)
            .is_err()
    })
}

/// php-src's `_php_check_ignore()`: whether a target encoding asks to skip
/// what it can't convert, where `iconv()` itself gets that wrong.
pub(crate) fn check_ignore_suffix(target_charset: &[u8]) -> bool {
    if !is_ignore_broken() {
        return false;
    }
    let charset_text = cut_at_nul(target_charset);
    (charset_text.len() >= 9 && charset_text.ends_with(b"//IGNORE"))
        || (charset_text.len() >= 19 && charset_text.ends_with(b"//IGNORE//TRANSLIT"))
}

/// `ICONV_IMPL` and `ICONV_VERSION`, as php-src's `config.m4` and
/// `get_iconv_version()` find them: glibc and its version, else unknown.
pub(crate) fn describe_iconv_library() -> (&'static str, String) {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn gnu_get_libc_version() -> *const libc::c_char;
        }
        // SAFETY: glibc returns a static NUL-terminated string.
        let version_text = unsafe { std::ffi::CStr::from_ptr(gnu_get_libc_version()) };
        ("glibc", version_text.to_string_lossy().into_owned())
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    {
        ("unknown", "unknown".to_string())
    }
}

/// The bytes before the first NUL, as C reads a PHP string.
pub(crate) fn cut_at_nul(text_bytes: &[u8]) -> &[u8] {
    match text_bytes.iter().position(|text_byte| *text_byte == 0) {
        Some(nul_position) => &text_bytes[..nul_position],
        None => text_bytes,
    }
}

fn make_charset_text(charset_name: &[u8]) -> CString {
    CString::new(cut_at_nul(charset_name)).unwrap_or_default()
}

fn read_errno_value() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}
