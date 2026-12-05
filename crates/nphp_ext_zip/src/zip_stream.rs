//! Entries as streams, ported from php-src's `zip_stream.c`: the
//! `zip://archive.zip#entry` wrapper (read only) and the streams of
//! `ZipArchive::getStream()`.

use std::ffi::c_int;
use std::rc::Rc;

use nphp_ext_api::php_stream::{
    NativeStreamBackend, NativeStreamOpening, NativeWrapperEntry, StreamContext, StreamOpenFlag,
};
use nphp_ext_api::{
    ArrayKey, FileKind, FileMetadata, NativeContext, NativeContextShortcut, NativeError, PhpString,
    PhpValue, ResourceHandle,
};
use nphp_libzip_sys as libzip;

use crate::make_c_text;
use crate::zip_archive::{SharedArchive, describe_entry_error};
use nphp_ext_api::virtual_path::MAX_PATH_LENGTH;

/// `zip://` (php-src's `php_stream_zip_wrapper`).
pub(crate) const ZIP_WRAPPER_ITEMS: &[NativeWrapperEntry] = &[NativeWrapperEntry {
    protocol_name: "zip",
    wrapper_label: "zip wrapper",
    open_stream: open_zip_url,
    path_operations: None,
    is_url: false,
    make_stream: None,
}];

/// php-src's `php_zip_stream_data_t`: an entry open for reading, with the
/// archive it came from, either the stream's own (the wrapper's) or one
/// shared with a `ZipArchive` (`getStream()`).
pub(crate) struct ZipEntryStream {
    entry_file: *mut libzip::zip_file_t,
    /// The wrapper's own archive, closed with the stream; null otherwise.
    owned_archive: *mut libzip::zip_t,
    /// Keeps a `ZipArchive`'s archive alive while the stream reads it.
    shared_archive: Option<Rc<SharedArchive>>,
    /// php-src's `stream->orig_path`, which `fstat()` opens again.
    origin_path: Vec<u8>,
    is_seekable: bool,
}

impl ZipEntryStream {
    /// The stream of an open entry (php-src's `php_stream_alloc()` with
    /// the seekable ops when libzip can seek in the entry).
    pub(crate) fn create_opening(
        entry_file: *mut libzip::zip_file_t,
        owned_archive: *mut libzip::zip_t,
        shared_archive: Option<Rc<SharedArchive>>,
        origin_path: Vec<u8>,
    ) -> NativeStreamOpening {
        // SAFETY: the entry is open.
        let is_seekable = unsafe { libzip::zip_file_is_seekable(entry_file) } > 0;
        NativeStreamOpening {
            stream_backend: Box::new(ZipEntryStream {
                entry_file,
                owned_archive,
                shared_archive,
                origin_path,
                is_seekable,
            }),
            stream_type: "zip",
            is_unbuffered: false,
            opened_path: None,
        }
    }

    /// Closes the entry, then the stream's own archive, once.
    fn close_entry(&mut self) {
        // SAFETY: each pointer is closed once and nulled.
        unsafe {
            if !self.entry_file.is_null() {
                libzip::zip_fclose(self.entry_file);
                self.entry_file = std::ptr::null_mut();
            }
            if !self.owned_archive.is_null() {
                if libzip::zip_close(self.owned_archive) != 0 {
                    libzip::zip_discard(self.owned_archive);
                }
                self.owned_archive = std::ptr::null_mut();
            }
        }
        self.shared_archive = None;
    }
}

impl Drop for ZipEntryStream {
    fn drop(&mut self) {
        self.close_entry();
    }
}

impl NativeStreamBackend for ZipEntryStream {
    /// php-src's `php_zip_ops_read()`.
    fn read_native(
        &mut self,
        native_context: &mut dyn NativeContext,
        read_buffer: &mut [u8],
    ) -> (Option<usize>, bool) {
        if self.entry_file.is_null() {
            return (Some(0), false);
        }
        // SAFETY: libzip writes at most the buffer's length.
        let read_count = unsafe {
            libzip::zip_fread(
                self.entry_file,
                read_buffer.as_mut_ptr().cast(),
                read_buffer.len() as u64,
            )
        };
        if read_count < 0 {
            let (_, error_message) = describe_entry_error(self.entry_file);
            native_context.report_warning(&format!("Zip stream error: {error_message}"));
            return (None, true);
        }
        let read_count = read_count as usize;
        (
            Some(read_count),
            read_count == 0 || read_count < read_buffer.len(),
        )
    }

    /// php-src's `php_zip_ops_write()`: takes everything, writes nothing.
    fn write_native(
        &mut self,
        _native_context: &mut dyn NativeContext,
        written_bytes: &[u8],
    ) -> Option<usize> {
        Some(written_bytes.len())
    }

    /// php-src's `php_zip_ops_seek()`.
    fn seek_native(
        &mut self,
        _native_context: &mut dyn NativeContext,
        seek_offset: i64,
        seek_whence: i64,
    ) -> Option<i64> {
        if self.entry_file.is_null() {
            return None;
        }
        // SAFETY: the entry is open.
        unsafe {
            let seek_result = libzip::zip_fseek(self.entry_file, seek_offset, seek_whence as c_int);
            let new_position = libzip::zip_ftell(self.entry_file);
            (seek_result == 0).then_some(new_position)
        }
    }

    fn flush_native(&mut self, _native_context: &mut dyn NativeContext) -> bool {
        true
    }

    /// php-src's `php_zip_ops_close()`.
    fn close_native(&mut self, _native_context: &mut dyn NativeContext) {
        self.close_entry();
    }

    fn can_seek_native(&self) -> bool {
        self.is_seekable
    }

    /// php-src's `php_zip_ops_stat()`: opens the archive again and stats
    /// the entry, for a stream the wrapper opened.
    fn stat_native(&mut self, _native_context: &mut dyn NativeContext) -> Option<FileMetadata> {
        let origin_path = make_c_text(&self.origin_path);
        let path_bytes = origin_path.as_bytes();
        let fragment_start = path_bytes.iter().position(|path_byte| *path_byte == b'#')?;
        let fragment_length = path_bytes.len() - fragment_start;
        let path_bytes = strip_zip_scheme(path_bytes);
        if path_bytes.len() >= MAX_PATH_LENGTH || path_bytes.len() < fragment_length {
            return None;
        }
        let archive_path = make_c_text(&path_bytes[..path_bytes.len() - fragment_length]);
        let entry_name = make_c_text(&path_bytes[path_bytes.len() - fragment_length + 1..]);
        let mut error_code: c_int = 0;
        let mut stat_result = libzip::zip_stat_t::create_empty();
        // SAFETY: the archive is opened, used and closed here.
        unsafe {
            let archive_pointer =
                libzip::zip_open(archive_path.as_ptr(), libzip::ZIP_CREATE, &mut error_code);
            if archive_pointer.is_null() {
                return None;
            }
            let stat_status = libzip::zip_stat(
                archive_pointer,
                entry_name.as_ptr(),
                libzip::ZIP_FL_NOCASE,
                &mut stat_result,
            );
            if libzip::zip_close(archive_pointer) != 0 {
                libzip::zip_discard(archive_pointer);
            }
            if stat_status != 0 {
                return None;
            }
        }
        let is_folder = path_bytes.last() == Some(&b'/');
        // `time_t` is 32 bits on some systems.
        #[allow(clippy::unnecessary_cast)]
        let modify_time = stat_result.mtime as i64;
        Some(FileMetadata {
            file_kind: if is_folder {
                FileKind::DirectoryNode
            } else {
                FileKind::PlainFile
            },
            file_mode: if is_folder { 0o040000 } else { 0o100000 },
            file_size: if is_folder { 0 } else { stat_result.size },
            device_id: 0,
            inode_number: u64::MAX,
            link_count: 1,
            user_id: 0,
            group_id: 0,
            special_device_id: u64::MAX,
            access_time: modify_time,
            modify_time,
            change_time: modify_time,
            block_size: u64::MAX,
            block_count: u64::MAX,
        })
    }
}

/// The path after a leading `zip://` (any case).
fn strip_zip_scheme(path_bytes: &[u8]) -> &[u8] {
    if path_bytes.len() >= 6 && path_bytes[..6].eq_ignore_ascii_case(b"zip://") {
        &path_bytes[6..]
    } else {
        path_bytes
    }
}

/// The context's `zip` `password` option.
fn read_password_option(stream_context: &Option<ResourceHandle>) -> Option<PhpValue> {
    let context_payload = stream_context.as_ref()?.get_payload::<StreamContext>()?;
    let option_array = context_payload.option_array.borrow();
    let PhpValue::Array(zip_option_array) = option_array
        .get_value(&ArrayKey::String(PhpString::from("zip")))?
        .resolve_reference()
    else {
        return None;
    };
    zip_option_array
        .get_value(&ArrayKey::String(PhpString::from("password")))
        .map(|password_value| password_value.resolve_reference())
}

/// php-src's `php_stream_zip_opener()`: `zip://archive.zip#entry`, read
/// only; `Ok(None)` when it fails (the streams warn).
fn open_zip_url(
    native_context: &mut dyn NativeContext,
    url_bytes: &[u8],
    mode_bytes: &[u8],
    _open_flag: StreamOpenFlag,
    stream_context: Option<ResourceHandle>,
) -> Result<Option<NativeStreamOpening>, NativeError> {
    let url_text = make_c_text(url_bytes);
    let url_bytes = url_text.as_bytes();
    let Some(fragment_start) = url_bytes.iter().position(|url_byte| *url_byte == b'#') else {
        return Ok(None);
    };
    let fragment_length = url_bytes.len() - fragment_start;
    let path_bytes = strip_zip_scheme(url_bytes);
    if path_bytes.len() >= MAX_PATH_LENGTH
        || mode_bytes.first() != Some(&b'r')
        || path_bytes.len() < fragment_length
    {
        return Ok(None);
    }
    let archive_path = make_c_text(&path_bytes[..path_bytes.len() - fragment_length]);
    let entry_name = make_c_text(&path_bytes[path_bytes.len() - fragment_length + 1..]);
    let mut error_code: c_int = 0;
    // SAFETY: libzip opens the archive by path; it is closed with the
    // stream, or below.
    let archive_pointer =
        unsafe { libzip::zip_open(archive_path.as_ptr(), libzip::ZIP_CREATE, &mut error_code) };
    if archive_pointer.is_null() {
        return Ok(None);
    }
    if let Some(password_value) = read_password_option(&stream_context) {
        let is_set = match &password_value {
            PhpValue::String(password_text) => {
                let password_c_text = make_c_text(password_text.get_byte_slice());
                // SAFETY: the archive is open; libzip copies the password.
                unsafe {
                    libzip::zip_set_default_password(archive_pointer, password_c_text.as_ptr()) == 0
                }
            }
            _ => false,
        };
        if !is_set {
            native_context.report_warning("Can't set zip password");
        }
    }
    // SAFETY: the archive is open.
    let entry_file = unsafe { libzip::zip_fopen(archive_pointer, entry_name.as_ptr(), 0) };
    if entry_file.is_null() {
        // SAFETY: the archive is open and unused.
        unsafe {
            if libzip::zip_close(archive_pointer) != 0 {
                libzip::zip_discard(archive_pointer);
            }
        }
        return Ok(None);
    }
    Ok(Some(ZipEntryStream::create_opening(
        entry_file,
        archive_pointer,
        None,
        url_bytes.to_vec(),
    )))
}
