//! The `phar://` wrapper, ported from php-src's `ext/phar/stream.c` and
//! `dirstream.c`: opening entries for reading and writing (and the stub
//! for `include 'phar://app.phar'`), `stat()`, `opendir()`, `unlink()`,
//! `rename()`, `mkdir()` and `rmdir()`.

use std::rc::Rc;

use nphp_ext_api::php_stream::{
    NativePathOperations, NativeStreamBackend, NativeStreamOpening, NativeWrapperEntry,
    StreamOpenFlag, log_wrapper_error,
};
use nphp_ext_api::{
    FileKind, FileMetadata, NativeContext, NativeContextShortcut, NativeError, ResourceHandle,
};

use crate::phar_archive::{
    DEFAULT_DIRECTORY_PERMISSION, ENTRY_PERMISSION_MASK, PharArchive, PharEntry, SharedArchive,
    describe_bytes, expand_archive_path, find_open_archive, is_readonly_setting, open_archive_file,
    read_archive_stub, read_entry_content, read_phar_registry,
};
use crate::phar_path::{
    ExtensionDetection, PathCheckResult, check_entry_path, detect_archive_extension,
    is_magic_phar_path, split_archive_name,
};
use crate::phar_write::{flush_archive, prepare_entry_for_write, store_entry_content};

pub(crate) static PHAR_PATH_OPERATIONS: NativePathOperations = NativePathOperations {
    stat_url: stat_phar_url,
    open_directory: open_phar_directory,
    unlink_url: unlink_phar_url,
    rename_url: rename_phar_url,
    make_directory: make_phar_directory,
    remove_directory: remove_phar_directory,
    directory_stream_type: "phar dir",
};

pub(crate) const PHAR_WRAPPER_ITEMS: &[NativeWrapperEntry] = &[NativeWrapperEntry {
    protocol_name: "phar",
    wrapper_label: "phar",
    open_stream: open_phar_url,
    path_operations: Some(&PHAR_PATH_OPERATIONS),
    is_url: false,
    make_stream: None,
}];

/// Where a wrapper error goes (php-src's `php_stream_wrapper_log_error()`
/// with and without `REPORT_ERRORS`, and `PHP_STREAM_URL_STAT_QUIET`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum ErrorSink {
    /// Kept for the open's "Failed to open stream" warning.
    LoggedError,
    /// A warning at once.
    ReportedWarning,
    QuietError,
}

fn report_wrapper_error(
    native_context: &mut dyn NativeContext,
    error_sink: ErrorSink,
    error_message: String,
) {
    match error_sink {
        ErrorSink::LoggedError => log_wrapper_error(native_context, error_message),
        ErrorSink::ReportedWarning => native_context.report_warning(&error_message),
        ErrorSink::QuietError => {}
    }
}

/// A parsed `phar://` URL: the archive (php-src's `host`) and the path in
/// it (with its leading slash).
struct PharUrl {
    archive_name: Vec<u8>,
    entry_path: Vec<u8>,
}

/// php-src's `phar_parse_url()`: the URL split, and its archive opened
/// (or created, for writing).
fn parse_phar_url(
    native_context: &mut dyn NativeContext,
    url_bytes: &[u8],
    mode_bytes: &[u8],
    error_sink: ErrorSink,
) -> Option<PharUrl> {
    if url_bytes.len() < 7 || !url_bytes[..7].eq_ignore_ascii_case(b"phar://") {
        return None;
    }
    if mode_bytes.first() == Some(&b'a') {
        report_wrapper_error(
            native_context,
            error_sink,
            "phar error: open mode append not supported".to_string(),
        );
        return None;
    }
    let is_write = is_write_mode(mode_bytes);
    let for_create = if mode_bytes.first() == Some(&b'w') {
        2
    } else {
        0
    };
    let split_url = match split_archive_name(native_context, url_bytes, 2, for_create) {
        Ok(split_url) => split_url,
        Err(Some(archive_part)) => {
            report_wrapper_error(
                native_context,
                error_sink,
                format!(
                    "phar error: no directory in \"{}\", must have at least phar://{}/ for root directory (always use full path to a new phar)",
                    describe_bytes(url_bytes),
                    describe_bytes(&archive_part)
                ),
            );
            return None;
        }
        Err(None) => {
            report_wrapper_error(
                native_context,
                error_sink,
                format!(
                    "phar error: invalid url or non-existent phar \"{}\"",
                    describe_bytes(url_bytes)
                ),
            );
            return None;
        }
    };
    if is_write {
        let known_archive =
            read_phar_registry(native_context).find_archive(&split_url.archive_name);
        if is_readonly_setting(native_context)
            && !known_archive.is_some_and(|known_archive| known_archive.borrow().is_data)
        {
            report_wrapper_error(
                native_context,
                error_sink,
                "phar error: write operations disabled by the php.ini setting phar.readonly"
                    .to_string(),
            );
            return None;
        }
        if let Err(error_message) =
            open_or_create_archive(native_context, &split_url.archive_name, None, false, true)
        {
            if let Some(error_message) = error_message {
                report_wrapper_error(native_context, error_sink, error_message);
            }
            return None;
        }
    } else if let Err(error_message) = open_archive_file(
        native_context,
        &split_url.archive_name,
        None,
        error_sink != ErrorSink::QuietError,
    ) {
        if let Some(error_message) = error_message {
            report_wrapper_error(native_context, error_sink, error_message);
        }
        return None;
    }
    Some(PharUrl {
        archive_name: split_url.archive_name,
        entry_path: split_url.entry_path,
    })
}

fn is_write_mode(mode_bytes: &[u8]) -> bool {
    mode_bytes.first() == Some(&b'w')
        || (mode_bytes.first() == Some(&b'r') && mode_bytes.get(1) == Some(&b'+'))
}

/// The archive a parsed URL names (php-src's `phar_get_archive()` by its
/// host).
fn find_url_archive(
    native_context: &mut dyn NativeContext,
    archive_name: &[u8],
) -> Result<SharedArchive, Option<String>> {
    match find_open_archive(native_context, archive_name, None) {
        Ok(Some(shared_archive)) => Ok(shared_archive),
        Ok(None) => Err(None),
        Err(error_message) => Err(Some(error_message)),
    }
}

/// php-src's `phar_open_or_create_filename()`.
pub(crate) fn open_or_create_archive(
    native_context: &mut dyn NativeContext,
    file_name: &[u8],
    alias_name: Option<&[u8]>,
    is_data: bool,
    report_errors: bool,
) -> Result<SharedArchive, Option<String>> {
    let executable_kind = u8::from(!is_data);
    let mut extension_found = matches!(
        detect_archive_extension(native_context, file_name, executable_kind, 0, true),
        ExtensionDetection::FoundExtension(..)
    );
    let mut extension_text = Vec::new();
    if !extension_found {
        match detect_archive_extension(native_context, file_name, executable_kind, 1, true) {
            ExtensionDetection::FoundExtension(extension_start, extension_length) => {
                extension_text =
                    file_name[extension_start..extension_start + extension_length].to_vec();
                extension_found = true;
            }
            ExtensionDetection::UrlPath => {
                return Err(Some(format!(
                    "Cannot create a phar archive from a URL like \"{}\". Phar objects can only be created from local files",
                    describe_bytes(file_name)
                )));
            }
            _ => {
                return Err(Some(format!(
                    "Cannot create phar '{}', file extension (or combination) not recognised or the directory does not exist",
                    describe_bytes(file_name)
                )));
            }
        }
    }
    debug_assert!(extension_found);
    match crate::phar_archive::find_parsed_archive(native_context, file_name, alias_name, is_data) {
        Ok(Some(shared_archive)) => {
            {
                let archive_data = shared_archive.borrow();
                if archive_data.is_data && !archive_data.is_tar && !archive_data.is_zip {
                    return Err(Some(format!(
                        "Cannot open '{}' as a PharData object. Use Phar::__construct() for executable archives",
                        describe_bytes(file_name)
                    )));
                }
            }
            let is_readonly = is_readonly_setting(native_context);
            let mut archive_data = shared_archive.borrow_mut();
            if !is_readonly || archive_data.is_data {
                archive_data.is_writable = true;
            }
            drop(archive_data);
            return Ok(shared_archive);
        }
        Ok(None) => {}
        Err(error_message) => return Err(Some(error_message)),
    }
    let lower_extension = extension_text.to_ascii_lowercase();
    if lower_extension.len() > 3
        && let Some(zip_index) = lower_extension
            .iter()
            .position(|ext_byte| *ext_byte == b'z')
        && lower_extension[zip_index..].starts_with(b"zip")
        && crate::phar_archive::read_archive_file(native_context, file_name).is_none()
    {
        return Err(Some(format!(
            "phar error: creating zip-based phar \"{}\" is not supported yet",
            describe_bytes(file_name)
        )));
    }
    if lower_extension.len() > 3
        && let Some(tar_index) = lower_extension
            .iter()
            .position(|ext_byte| *ext_byte == b't')
        && lower_extension[tar_index..].starts_with(b"tar")
        && crate::phar_archive::read_archive_file(native_context, file_name).is_none()
    {
        return Err(Some(format!(
            "phar error: creating tar-based phar \"{}\" is not supported yet",
            describe_bytes(file_name)
        )));
    }
    create_or_parse_archive(
        native_context,
        file_name,
        alias_name,
        is_data,
        report_errors,
    )
}

/// php-src's `phar_create_or_parse_filename()`.
fn create_or_parse_archive(
    native_context: &mut dyn NativeContext,
    file_name: &[u8],
    alias_name: Option<&[u8]>,
    is_data: bool,
    report_errors: bool,
) -> Result<SharedArchive, Option<String>> {
    if let Some((real_path, file_bytes)) =
        crate::phar_archive::read_archive_file(native_context, file_name)
    {
        let shared_archive = crate::phar_archive::parse_archive_bytes(
            native_context,
            file_bytes,
            &real_path,
            alias_name,
        )
        .map_err(Some)?;
        let is_readonly = is_readonly_setting(native_context);
        {
            let mut archive_data = shared_archive.borrow_mut();
            if archive_data.is_data || !is_readonly {
                archive_data.is_writable = true;
            }
        }
        return Ok(shared_archive);
    }
    if is_readonly_setting(native_context) && !is_data {
        return Err(report_errors.then(|| {
            format!(
                "creating archive \"{}\" disabled by the php.ini setting phar.readonly",
                describe_bytes(file_name)
            )
        }));
    }
    let Some(file_path) = expand_archive_path(native_context, file_name) else {
        return Err(None);
    };
    let mut phar_archive = PharArchive {
        extension_length: crate::phar_archive::find_extension_length(&file_path),
        file_path,
        version_text: crate::phar_archive::API_VERSION_TEXT.to_string(),
        is_temporary_alias: alias_name.is_none(),
        is_writable: true,
        is_brand_new: true,
        ..PharArchive::default()
    };
    let alias_name = if is_data {
        phar_archive.is_data = true;
        phar_archive.is_tar = true;
        phar_archive.alias_name = phar_archive.file_path.clone();
        None
    } else {
        if let Some(alias_name) = alias_name
            && let Some(other_archive) = read_phar_registry(native_context).find_alias(alias_name)
            && !crate::phar_archive::free_alias(native_context, &other_archive, alias_name)
        {
            return Err(Some(format!(
                "phar error: phar \"{}\" cannot set alias \"{}\", already in use by another phar archive",
                phar_archive.describe_file_path(),
                describe_bytes(alias_name)
            )));
        }
        phar_archive.alias_name = alias_name
            .map(<[u8]>::to_vec)
            .unwrap_or_else(|| phar_archive.file_path.clone());
        alias_name
    };
    let shared_archive = Rc::new(std::cell::RefCell::new(phar_archive));
    let phar_registry = read_phar_registry(native_context);
    phar_registry.add_archive(&shared_archive);
    if let Some(alias_name) = alias_name.filter(|alias_name| !alias_name.is_empty()) {
        phar_registry.set_alias(alias_name, &shared_archive);
    }
    Ok(shared_archive)
}

/// php-src's `phar_get_entry_info_dir()` for reading: `Ok(None)` when it
/// isn't there.
fn find_readable_entry(
    archive_data: &PharArchive,
    entry_path: &[u8],
    check_security: bool,
) -> Result<Option<PharEntry>, String> {
    if check_security && is_magic_phar_path(entry_path) {
        return Err(
            "phar error: cannot directly access magic \".phar\" directory or files within it"
                .to_string(),
        );
    }
    if entry_path.is_empty() {
        return Err("phar error: invalid path \"\" must not be empty".to_string());
    }
    let (check_result, checked_path) = check_entry_path(entry_path);
    if let PathCheckResult::PathInvalid(error_text) = check_result {
        return Err(format!(
            "phar error: invalid path \"{}\" contains {error_text}",
            describe_bytes(entry_path)
        ));
    }
    let Some(phar_entry) = archive_data.manifest.find_entry(&checked_path) else {
        return Ok(None);
    };
    if phar_entry.is_deleted {
        return Ok(None);
    }
    if phar_entry.is_directory {
        return Err(format!(
            "phar error: path \"{}\" is a directory",
            describe_bytes(&checked_path)
        ));
    }
    Ok(Some(phar_entry.clone()))
}

/// php-src's `phar_wrapper_open_url()`.
fn open_phar_url(
    native_context: &mut dyn NativeContext,
    url_bytes: &[u8],
    mode_bytes: &[u8],
    open_flag: StreamOpenFlag,
    stream_context: Option<ResourceHandle>,
) -> Result<Option<NativeStreamOpening>, NativeError> {
    let _ = stream_context;
    let Some(phar_url) = parse_phar_url(
        native_context,
        url_bytes,
        mode_bytes,
        ErrorSink::LoggedError,
    ) else {
        return Ok(None);
    };
    let internal_path = phar_url.entry_path[1..].to_vec();
    let shared_archive = match find_url_archive(native_context, &phar_url.archive_name) {
        Ok(shared_archive) => shared_archive,
        Err(error_message) => {
            log_wrapper_error(
                native_context,
                error_message.unwrap_or_else(|| {
                    format!(
                        "phar error: \"{}\" is not a file in phar \"{}\"",
                        describe_bytes(&internal_path),
                        describe_bytes(&phar_url.archive_name)
                    )
                }),
            );
            return Ok(None);
        }
    };
    let archive_path = shared_archive.borrow().file_path.clone();
    if is_write_mode(mode_bytes) {
        let is_truncated = mode_bytes.first() == Some(&b'w');
        let entry_name = match prepare_entry_for_write(
            native_context,
            &shared_archive,
            &internal_path,
            is_truncated,
            false,
            false,
        ) {
            Ok(entry_name) => entry_name,
            Err(error_message) => {
                log_wrapper_error(native_context, error_message);
                return Ok(None);
            }
        };
        let content_bytes = if is_truncated {
            Vec::new()
        } else {
            match read_entry_content(&shared_archive, &entry_name) {
                Ok(content_bytes) => content_bytes.to_vec(),
                Err(error_message) => {
                    log_wrapper_error(native_context, error_message);
                    return Ok(None);
                }
            }
        };
        let opened_path = make_opened_path(&archive_path, &entry_name);
        return Ok(Some(NativeStreamOpening {
            stream_backend: Box::new(PharEntryStream {
                shared_archive,
                entry_name,
                content_bytes: Rc::new(Vec::new()),
                write_buffer: Some(content_bytes),
                read_position: 0,
                is_changed: is_truncated,
                is_stub: false,
            }),
            stream_type: "phar stream",
            is_unbuffered: false,
            opened_path: Some(opened_path),
        }));
    }
    if internal_path.is_empty() && open_flag.is_for_include {
        // The stub runs.
        let stub_result = read_archive_stub(&shared_archive);
        return match stub_result {
            Ok(stub_bytes) => Ok(Some(NativeStreamOpening {
                stream_backend: Box::new(PharEntryStream {
                    shared_archive,
                    entry_name: Vec::new(),
                    content_bytes: Rc::new(stub_bytes),
                    write_buffer: None,
                    read_position: 0,
                    is_changed: false,
                    is_stub: true,
                }),
                stream_type: "phar stream",
                is_unbuffered: false,
                opened_path: Some(archive_path),
            })),
            Err(error_message) => {
                log_wrapper_error(native_context, error_message);
                Ok(None)
            }
        };
    }
    let found_entry = {
        let archive_data = shared_archive.borrow();
        find_readable_entry(&archive_data, &internal_path, false)
    };
    let phar_entry = match found_entry {
        Ok(Some(phar_entry)) => phar_entry,
        Ok(None) => {
            log_wrapper_error(
                native_context,
                format!(
                    "phar error: \"{}\" is not a file in phar \"{}\"",
                    describe_bytes(&internal_path),
                    describe_bytes(&phar_url.archive_name)
                ),
            );
            return Ok(None);
        }
        Err(error_message) => {
            log_wrapper_error(native_context, error_message);
            return Ok(None);
        }
    };
    let content_bytes = match read_entry_content(&shared_archive, &phar_entry.entry_name) {
        Ok(content_bytes) => content_bytes,
        Err(error_message) => {
            log_wrapper_error(native_context, error_message);
            return Ok(None);
        }
    };
    if open_flag.is_for_include {
        let phar_registry = read_phar_registry(native_context);
        if !phar_registry.is_directory_set {
            phar_registry.is_directory_set = true;
            phar_registry.include_directory = phar_entry
                .entry_name
                .iter()
                .rposition(|name_byte| *name_byte == b'/')
                .map(|slash_index| phar_entry.entry_name[..slash_index].to_vec());
        }
    }
    let opened_path = make_opened_path(&archive_path, &phar_entry.entry_name);
    Ok(Some(NativeStreamOpening {
        stream_backend: Box::new(PharEntryStream {
            shared_archive,
            entry_name: phar_entry.entry_name,
            content_bytes,
            write_buffer: None,
            read_position: 0,
            is_changed: false,
            is_stub: false,
        }),
        stream_type: "phar stream",
        is_unbuffered: false,
        opened_path: Some(opened_path),
    }))
}

/// `phar://<archive's full path>/<entry>`.
pub(crate) fn make_opened_path(archive_path: &[u8], entry_name: &[u8]) -> Vec<u8> {
    let mut opened_path = b"phar://".to_vec();
    opened_path.extend_from_slice(archive_path);
    opened_path.push(b'/');
    opened_path.extend_from_slice(entry_name);
    opened_path
}

/// An open entry (php-src's `phar_entry_data` behind a stream).
struct PharEntryStream {
    shared_archive: SharedArchive,
    entry_name: Vec<u8>,
    /// What a read-only stream reads.
    content_bytes: Rc<Vec<u8>>,
    /// The contents of a stream opened for writing.
    write_buffer: Option<Vec<u8>>,
    read_position: usize,
    is_changed: bool,
    /// The stub of a `.phar` file, read by `include 'phar://app.phar'`.
    is_stub: bool,
}

impl PharEntryStream {
    fn read_content(&self) -> &[u8] {
        match &self.write_buffer {
            Some(write_buffer) => write_buffer,
            None => &self.content_bytes,
        }
    }
}

impl NativeStreamBackend for PharEntryStream {
    fn read_native(
        &mut self,
        _native_context: &mut dyn NativeContext,
        read_buffer: &mut [u8],
    ) -> (Option<usize>, bool) {
        let is_deleted = !self.is_stub
            && self
                .shared_archive
                .borrow()
                .manifest
                .find_entry(&self.entry_name)
                .is_none_or(|phar_entry| phar_entry.is_deleted);
        if is_deleted {
            return (None, true);
        }
        let content_bytes = self.read_content();
        let start_offset = self.read_position.min(content_bytes.len());
        let copied_length = read_buffer.len().min(content_bytes.len() - start_offset);
        read_buffer[..copied_length]
            .copy_from_slice(&content_bytes[start_offset..start_offset + copied_length]);
        self.read_position = start_offset + copied_length;
        let is_at_end = self.read_position == self.read_content().len();
        (Some(copied_length), is_at_end)
    }

    fn write_native(
        &mut self,
        native_context: &mut dyn NativeContext,
        written_bytes: &[u8],
    ) -> Option<usize> {
        let Some(write_buffer) = self.write_buffer.as_mut() else {
            let archive_text = self.shared_archive.borrow().describe_file_path();
            native_context.report_warning(&format!(
                "phar error: Could not write {} characters to \"{}\" in phar \"{archive_text}\"",
                written_bytes.len(),
                describe_bytes(&self.entry_name)
            ));
            return None;
        };
        let write_end = self.read_position + written_bytes.len();
        if write_buffer.len() < write_end {
            write_buffer.resize(write_end, 0);
        }
        write_buffer[self.read_position..write_end].copy_from_slice(written_bytes);
        self.read_position = write_end;
        self.is_changed = true;
        Some(written_bytes.len())
    }

    fn seek_native(
        &mut self,
        _native_context: &mut dyn NativeContext,
        seek_offset: i64,
        seek_whence: i64,
    ) -> Option<i64> {
        let content_length = self.read_content().len() as i64;
        let target_position = match seek_whence {
            2 => content_length.checked_add(seek_offset)?,
            1 => (self.read_position as i64).checked_add(seek_offset)?,
            0 => seek_offset,
            _ => 0,
        };
        if target_position > content_length || target_position < 0 {
            return None;
        }
        self.read_position = target_position as usize;
        Some(target_position)
    }

    fn flush_native(&mut self, native_context: &mut dyn NativeContext) -> bool {
        if !self.is_changed {
            return false;
        }
        self.is_changed = false;
        let content_bytes = self.write_buffer.clone().unwrap_or_default();
        store_entry_content(&self.shared_archive, &self.entry_name, content_bytes);
        if self.shared_archive.borrow().is_buffering {
            return true;
        }
        match flush_archive(native_context, &self.shared_archive, None) {
            Ok(()) => true,
            Err(error_message) => {
                native_context.report_warning(&error_message);
                false
            }
        }
    }

    fn close_native(&mut self, native_context: &mut dyn NativeContext) {
        self.flush_native(native_context);
    }

    fn can_seek_native(&self) -> bool {
        true
    }

    fn stat_native(&mut self, _native_context: &mut dyn NativeContext) -> Option<FileMetadata> {
        let archive_data = self.shared_archive.borrow();
        if self.is_stub {
            return Some(describe_entry_status(&archive_data, None));
        }
        let phar_entry = archive_data.manifest.find_entry(&self.entry_name)?;
        let mut file_metadata = describe_entry_status(&archive_data, Some(phar_entry));
        if let Some(write_buffer) = &self.write_buffer {
            file_metadata.file_size = write_buffer.len() as u64;
        }
        Some(file_metadata)
    }
}

/// php-src's `phar_dostat()`: an entry's status, or a folder's (`None`:
/// the root or a folder that only holds entries).
pub(crate) fn describe_entry_status(
    archive_data: &PharArchive,
    phar_entry: Option<&PharEntry>,
) -> FileMetadata {
    let (file_kind, mut file_mode, file_size, file_time, inode_number) = match phar_entry {
        Some(phar_entry) if !phar_entry.is_directory => (
            FileKind::PlainFile,
            (phar_entry.entry_flags & ENTRY_PERMISSION_MASK) | 0o100000,
            u64::from(phar_entry.uncompressed_size),
            i64::from(phar_entry.entry_timestamp),
            u64::from(phar_entry.inode_number),
        ),
        Some(phar_entry) => (
            FileKind::DirectoryNode,
            (phar_entry.entry_flags & ENTRY_PERMISSION_MASK) | 0o040000,
            0,
            i64::from(phar_entry.entry_timestamp),
            u64::from(phar_entry.inode_number),
        ),
        None => (
            FileKind::DirectoryNode,
            DEFAULT_DIRECTORY_PERMISSION | 0o040000,
            0,
            i64::from(archive_data.max_timestamp),
            0,
        ),
    };
    if !archive_data.is_writable {
        file_mode = (file_mode & 0o555) | (file_mode & !0o777);
    }
    FileMetadata {
        file_kind,
        file_mode,
        file_size,
        device_id: 0xc,
        inode_number,
        link_count: 1,
        user_id: 0,
        group_id: 0,
        special_device_id: u64::MAX,
        access_time: file_time,
        modify_time: file_time,
        change_time: file_time,
        block_size: u64::MAX,
        block_count: u64::MAX,
    }
}

/// php-src's `phar_wrapper_stat()`.
fn stat_phar_url(
    native_context: &mut dyn NativeContext,
    url_bytes: &[u8],
    _stat_flags: i64,
) -> Option<FileMetadata> {
    let phar_url = parse_phar_url(native_context, url_bytes, b"r", ErrorSink::QuietError)?;
    let shared_archive = find_url_archive(native_context, &phar_url.archive_name).ok()?;
    let archive_data = shared_archive.borrow();
    let internal_path = &phar_url.entry_path[1..];
    if internal_path.is_empty() {
        return Some(describe_entry_status(&archive_data, None));
    }
    if let Some(phar_entry) = archive_data.manifest.find_entry(internal_path) {
        return Some(describe_entry_status(&archive_data, Some(phar_entry)));
    }
    if archive_data.virtual_directory_set.contains(internal_path) {
        return Some(describe_entry_status(&archive_data, None));
    }
    None
}

/// php-src's `phar_make_dirstream()`: the names directly in a folder of
/// the archive (`/` for the root), sorted.
pub(crate) fn list_directory_names(
    archive_data: &PharArchive,
    directory_path: &[u8],
) -> Vec<Vec<u8>> {
    let mut name_items: Vec<Vec<u8>> = Vec::new();
    let is_root = directory_path == b"/";
    if (is_root && archive_data.manifest.count_entry_items() == 0)
        || is_magic_phar_path(directory_path)
    {
        return name_items;
    }
    for phar_entry in archive_data.manifest.iterate_entry_items() {
        let entry_name = &phar_entry.entry_name;
        if entry_name.len() <= directory_path.len()
            && (entry_name.is_empty()
                || entry_name.len() < directory_path.len()
                || entry_name.starts_with(directory_path))
        {
            continue;
        }
        let listed_name = if is_root {
            if is_magic_phar_path(entry_name) {
                continue;
            }
            match entry_name.iter().position(|name_byte| *name_byte == b'/') {
                Some(slash_index) => entry_name[..slash_index].to_vec(),
                None => entry_name.clone(),
            }
        } else {
            if !entry_name.starts_with(directory_path)
                || entry_name.get(directory_path.len()) != Some(&b'/')
            {
                continue;
            }
            let rest_name = &entry_name[directory_path.len() + 1..];
            match rest_name.iter().position(|name_byte| *name_byte == b'/') {
                Some(slash_index) => rest_name[..slash_index].to_vec(),
                None => rest_name.to_vec(),
            }
        };
        if !listed_name.is_empty() && !name_items.contains(&listed_name) {
            name_items.push(listed_name);
        }
    }
    name_items.sort();
    name_items
}

/// php-src's `phar_wrapper_open_dir()`.
fn open_phar_directory(
    native_context: &mut dyn NativeContext,
    url_bytes: &[u8],
    _stream_context: Option<ResourceHandle>,
) -> Option<Vec<Vec<u8>>> {
    let Some(phar_url) = parse_phar_url(native_context, url_bytes, b"r", ErrorSink::LoggedError)
    else {
        log_wrapper_error(
            native_context,
            format!("phar url \"{}\" is unknown", describe_bytes(url_bytes)),
        );
        return None;
    };
    let shared_archive = match find_url_archive(native_context, &phar_url.archive_name) {
        Ok(shared_archive) => shared_archive,
        Err(error_message) => {
            log_wrapper_error(
                native_context,
                error_message.unwrap_or_else(|| {
                    format!(
                        "phar file \"{}\" is unknown",
                        describe_bytes(&phar_url.archive_name)
                    )
                }),
            );
            return None;
        }
    };
    let archive_data = shared_archive.borrow();
    if phar_url.entry_path == b"/" {
        return Some(list_directory_names(&archive_data, b"/"));
    }
    let internal_path = &phar_url.entry_path[1..];
    match archive_data.manifest.find_entry(internal_path) {
        Some(phar_entry) if !phar_entry.is_directory => None,
        Some(_) => Some(list_directory_names(&archive_data, internal_path)),
        None => archive_data
            .manifest
            .iterate_entry_items()
            .any(|phar_entry| phar_entry.entry_name.starts_with(internal_path))
            .then(|| list_directory_names(&archive_data, internal_path)),
    }
}

/// php-src's `phar_wrapper_unlink()`.
fn unlink_phar_url(
    native_context: &mut dyn NativeContext,
    url_bytes: &[u8],
    _unlink_options: i64,
    _stream_context: Option<ResourceHandle>,
) -> bool {
    let Some(phar_url) =
        parse_phar_url(native_context, url_bytes, b"rb", ErrorSink::ReportedWarning)
    else {
        native_context.report_warning("phar error: unlink failed");
        return false;
    };
    let known_archive = read_phar_registry(native_context).find_archive(&phar_url.archive_name);
    if is_readonly_setting(native_context)
        && !known_archive.is_some_and(|known_archive| known_archive.borrow().is_data)
    {
        native_context.report_warning(
            "phar error: write operations disabled by the php.ini setting phar.readonly",
        );
        return false;
    }
    let internal_path = phar_url.entry_path[1..].to_vec();
    let Ok(shared_archive) = find_url_archive(native_context, &phar_url.archive_name) else {
        native_context.report_warning(&format!(
            "unlink of \"{}\" failed, file does not exist",
            describe_bytes(url_bytes)
        ));
        return false;
    };
    let found_entry = {
        let archive_data = shared_archive.borrow();
        find_readable_entry(&archive_data, &internal_path, true)
    };
    let phar_entry = match found_entry {
        Ok(Some(phar_entry)) => phar_entry,
        Ok(None) => {
            native_context.report_warning(&format!(
                "unlink of \"{}\" failed, file does not exist",
                describe_bytes(url_bytes)
            ));
            return false;
        }
        Err(error_message) => {
            native_context.report_warning(&format!(
                "unlink of \"{}\" failed: {error_message}",
                describe_bytes(url_bytes)
            ));
            return false;
        }
    };
    remove_archive_entry(native_context, &shared_archive, &phar_entry.entry_name);
    true
}

/// php-src's `phar_entry_remove()`: the entry is marked deleted and the
/// archive written (unless it is buffering).
pub(crate) fn remove_archive_entry(
    native_context: &mut dyn NativeContext,
    shared_archive: &SharedArchive,
    entry_name: &[u8],
) {
    let is_buffering = {
        let mut archive_data = shared_archive.borrow_mut();
        if let Some(phar_entry) = archive_data.manifest.find_entry_mut(entry_name) {
            phar_entry.is_deleted = true;
            phar_entry.is_modified = true;
        }
        archive_data.is_modified = true;
        archive_data.is_buffering
    };
    if !is_buffering && let Err(error_message) = flush_archive(native_context, shared_archive, None)
    {
        native_context.report_warning(&error_message);
    }
}

/// php-src's `phar_wrapper_rename()`.
fn rename_phar_url(
    native_context: &mut dyn NativeContext,
    from_url: &[u8],
    to_url: &[u8],
    _rename_options: i64,
    _stream_context: Option<ResourceHandle>,
) -> bool {
    let cannot_rename = |reason_text: String| {
        format!(
            "phar error: cannot rename \"{}\" to \"{}\": {reason_text}",
            describe_bytes(from_url),
            describe_bytes(to_url)
        )
    };
    let Some(from_parsed) = parse_phar_url(native_context, from_url, b"wb", ErrorSink::QuietError)
    else {
        native_context.report_warning(&cannot_rename(format!(
            "invalid or non-writable url \"{}\"",
            describe_bytes(from_url)
        )));
        return false;
    };
    let from_archive = find_url_archive(native_context, &from_parsed.archive_name).ok();
    if is_readonly_setting(native_context)
        && !from_archive
            .as_ref()
            .is_some_and(|from_archive| from_archive.borrow().is_data)
    {
        native_context.report_warning(
            "phar error: Write operations disabled by the php.ini setting phar.readonly",
        );
        return false;
    }
    let Some(to_parsed) = parse_phar_url(native_context, to_url, b"wb", ErrorSink::QuietError)
    else {
        native_context.report_warning(&cannot_rename(format!(
            "invalid or non-writable url \"{}\"",
            describe_bytes(to_url)
        )));
        return false;
    };
    let Some(from_archive) = from_archive else {
        return false;
    };
    let Ok(to_archive) = find_url_archive(native_context, &to_parsed.archive_name) else {
        return false;
    };
    if !Rc::ptr_eq(&from_archive, &to_archive) {
        native_context.report_warning(&cannot_rename(
            "not within the same phar archive".to_string(),
        ));
        return false;
    }
    let from_name = from_parsed.entry_path[1..].to_vec();
    let to_name = to_parsed.entry_path[1..].to_vec();
    let mut archive_data = from_archive.borrow_mut();
    let Some(mut moved_entry) = archive_data
        .manifest
        .find_entry(&from_name)
        .filter(|phar_entry| !phar_entry.is_deleted)
        .cloned()
    else {
        let is_directory = archive_data.virtual_directory_set.contains(&from_name);
        drop(archive_data);
        if !is_directory {
            native_context.report_warning(&cannot_rename(
                "from extracted file does not exist".to_string(),
            ));
            return false;
        }
        native_context.report_warning(&cannot_rename(
            "renaming directories is not supported yet".to_string(),
        ));
        return false;
    };
    if let Some(from_entry) = archive_data.manifest.find_entry_mut(&from_name) {
        from_entry.is_deleted = true;
    }
    let content_result = {
        drop(archive_data);
        read_entry_content(&from_archive, &from_name)
    };
    let content_bytes = match content_result {
        Ok(content_bytes) => content_bytes,
        Err(error_message) => {
            native_context.report_warning(&cannot_rename(error_message));
            return false;
        }
    };
    moved_entry.entry_name = to_name.clone();
    moved_entry.is_deleted = false;
    moved_entry.is_modified = true;
    moved_entry.changed_content = Some(content_bytes);
    {
        let mut archive_data = from_archive.borrow_mut();
        moved_entry.inode_number = archive_data.compute_inode_number(&to_name);
        archive_data.add_virtual_directories(&to_name);
        archive_data.manifest.insert_entry(moved_entry);
        archive_data.is_modified = true;
    }
    if let Err(error_message) = flush_archive(native_context, &from_archive, None) {
        native_context.report_warning(&cannot_rename(error_message));
        return false;
    }
    true
}

/// php-src's `phar_wrapper_mkdir()`.
fn make_phar_directory(
    native_context: &mut dyn NativeContext,
    url_bytes: &[u8],
    _permission_mode: u32,
    _mkdir_options: i64,
    _stream_context: Option<ResourceHandle>,
) -> bool {
    let split_result = split_archive_name(native_context, url_bytes, 2, 2);
    let Ok(split_url) = split_result else {
        native_context.report_warning(&format!(
            "phar error: cannot create directory \"{}\", no phar archive specified",
            describe_bytes(url_bytes)
        ));
        return false;
    };
    let shared_archive = match find_url_archive(native_context, &split_url.archive_name) {
        Ok(shared_archive) => shared_archive,
        Err(_) => {
            match open_or_create_archive(native_context, &split_url.archive_name, None, false, true)
            {
                Ok(shared_archive) => shared_archive,
                Err(error_message) => {
                    native_context.report_warning(&format!(
                    "phar error: cannot create directory \"{}\" in phar \"{}\", error retrieving phar information: {}",
                    describe_bytes(&split_url.entry_path),
                    describe_bytes(&split_url.archive_name),
                    error_message.unwrap_or_default()
                ));
                    return false;
                }
            }
        }
    };
    let internal_path = split_url.entry_path[1..].to_vec();
    let is_existing = {
        let archive_data = shared_archive.borrow();
        archive_data.manifest.find_entry(&internal_path).is_some()
            || archive_data.virtual_directory_set.contains(&internal_path)
    };
    if is_existing {
        native_context.report_warning(&format!(
            "phar error: cannot create directory \"{}\" in phar \"{}\", directory already exists",
            describe_bytes(&internal_path),
            shared_archive.borrow().describe_file_path()
        ));
        return false;
    }
    if is_readonly_setting(native_context) && !shared_archive.borrow().is_data {
        native_context.report_warning(&format!(
            "phar error: cannot create directory \"{}\" in phar \"{}\", write operations disabled",
            describe_bytes(&internal_path),
            shared_archive.borrow().describe_file_path()
        ));
        return false;
    }
    let mut directory_name = internal_path.clone();
    directory_name.push(b'/');
    if let Err(error_message) = prepare_entry_for_write(
        native_context,
        &shared_archive,
        &directory_name,
        false,
        true,
        false,
    ) {
        native_context.report_warning(&format!(
            "phar error: cannot create directory \"{}\" in phar \"{}\", {error_message}",
            describe_bytes(&internal_path),
            shared_archive.borrow().describe_file_path()
        ));
        return false;
    }
    if !shared_archive.borrow().is_buffering
        && let Err(error_message) = flush_archive(native_context, &shared_archive, None)
    {
        native_context.report_warning(&format!(
            "phar error: cannot create directory \"{}\" in phar \"{}\", {error_message}",
            describe_bytes(&internal_path),
            shared_archive.borrow().describe_file_path()
        ));
        return false;
    }
    true
}

/// php-src's `phar_wrapper_rmdir()`.
fn remove_phar_directory(
    native_context: &mut dyn NativeContext,
    url_bytes: &[u8],
    _rmdir_options: i64,
    _stream_context: Option<ResourceHandle>,
) -> bool {
    let Ok(split_url) = split_archive_name(native_context, url_bytes, 2, 2) else {
        native_context.report_warning(&format!(
            "phar error: cannot remove directory \"{}\", no phar archive specified, or phar archive does not exist",
            describe_bytes(url_bytes)
        ));
        return false;
    };
    let Ok(shared_archive) = find_url_archive(native_context, &split_url.archive_name) else {
        native_context.report_warning(&format!(
            "phar error: cannot remove directory \"{}\", no phar archive specified, or phar archive does not exist",
            describe_bytes(url_bytes)
        ));
        return false;
    };
    if is_readonly_setting(native_context) && !shared_archive.borrow().is_data {
        native_context.report_warning(&format!(
            "phar error: cannot rmdir directory \"{}\", write operations disabled",
            describe_bytes(url_bytes)
        ));
        return false;
    }
    let internal_path = split_url.entry_path[1..].to_vec();
    let (is_directory_entry, has_children) = {
        let archive_data = shared_archive.borrow();
        let is_directory_entry = archive_data
            .manifest
            .find_entry(&internal_path)
            .is_some_and(|phar_entry| phar_entry.is_directory && !phar_entry.is_deleted);
        let mut child_prefix = internal_path.clone();
        child_prefix.push(b'/');
        let has_children = archive_data
            .manifest
            .iterate_entry_items()
            .any(|phar_entry| {
                !phar_entry.is_deleted && phar_entry.entry_name.starts_with(&child_prefix)
            });
        (is_directory_entry, has_children)
    };
    if !is_directory_entry {
        native_context.report_warning(&format!(
            "phar error: cannot remove directory \"{}\" in phar \"{}\", directory does not exist",
            describe_bytes(&internal_path),
            describe_bytes(&split_url.archive_name)
        ));
        return false;
    }
    if has_children {
        native_context.report_warning("phar error: Directory not empty");
        return false;
    }
    remove_archive_entry(native_context, &shared_archive, &internal_path);
    true
}
