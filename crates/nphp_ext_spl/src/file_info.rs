//! `SplFileInfo`, ported from php-src's `ext/spl/spl_directory.c`, and the
//! state it shares with the directory iterators (`directory_iterator.rs`).
//!
//! As in php-src, one kind of object data serves every class: an
//! `SplFileInfo` keeps a path and a file name; a directory iterator keeps
//! the directory's entries and the current one, and builds the file name
//! from the path and the entry when it is asked for. Every file operation
//! goes through the request's `FileAccess`.
//!
//! `SplFileObject` keeps its open file in the same data
//! (`file_object.rs`).

use std::cell::RefCell;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::rc::Rc;

use nphp_ext_api::{
    AccessMode, ArrayKey, FileAccess, FileKind, NativeClass, NativeContext, NativeContextShortcut,
    NativeError, NativeHandler, NativeResult, ObjectHandle, ObjectPayload, PhpString, PhpValue,
    make_string_value,
};

use crate::directory_iterator::create_directory_cursor;

/// `FilesystemIterator::CURRENT_AS_SELF`.
pub(crate) const CURRENT_AS_SELF_FLAG: i64 = 0x10;
/// `FilesystemIterator::CURRENT_AS_PATHNAME`.
pub(crate) const CURRENT_AS_PATHNAME_FLAG: i64 = 0x20;
/// `FilesystemIterator::CURRENT_MODE_MASK`.
pub(crate) const CURRENT_MODE_MASK: i64 = 0xF0;
/// `FilesystemIterator::KEY_AS_FILENAME`.
pub(crate) const KEY_AS_FILENAME_FLAG: i64 = 0x100;
/// `FilesystemIterator::KEY_MODE_MASK`.
pub(crate) const KEY_MODE_MASK: i64 = 0xF00;
/// `FilesystemIterator::SKIP_DOTS`.
pub(crate) const SKIP_DOTS_FLAG: i64 = 0x1000;
/// `FilesystemIterator::FOLLOW_SYMLINKS`.
pub(crate) const FOLLOW_SYMLINKS_FLAG: i64 = 0x4000;
/// `FilesystemIterator::OTHER_MODE_MASK`.
pub(crate) const OTHER_MODE_MASK: i64 = 0x7000;

pub(crate) const FILE_INFO_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: "SplFileInfo",
        create_payload: Some(create_info_payload),
    },
    NativeClass {
        class_name: "DirectoryIterator",
        create_payload: Some(create_directory_payload),
    },
    NativeClass {
        class_name: "FilesystemIterator",
        create_payload: Some(create_filesystem_payload),
    },
    NativeClass {
        class_name: "GlobIterator",
        create_payload: Some(create_glob_payload),
    },
    NativeClass {
        class_name: "SplFileObject",
        create_payload: Some(create_file_object_payload),
    },
];

pub(crate) const FILE_INFO_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("SplFileInfo", "__construct", run_info_construct),
    ("SplFileInfo", "getPath", run_info_get_path),
    ("SplFileInfo", "getFilename", run_info_get_filename),
    ("SplFileInfo", "getExtension", run_info_get_extension),
    ("SplFileInfo", "getBasename", run_info_get_basename),
    ("SplFileInfo", "getPathname", run_info_get_pathname),
    ("SplFileInfo", "getPerms", run_info_get_perms),
    ("SplFileInfo", "getInode", run_info_get_inode),
    ("SplFileInfo", "getSize", run_info_get_size),
    ("SplFileInfo", "getOwner", run_info_get_owner),
    ("SplFileInfo", "getGroup", run_info_get_group),
    ("SplFileInfo", "getATime", run_info_get_access_time),
    ("SplFileInfo", "getMTime", run_info_get_modify_time),
    ("SplFileInfo", "getCTime", run_info_get_change_time),
    ("SplFileInfo", "getType", run_info_get_type),
    ("SplFileInfo", "isWritable", run_info_is_writable),
    ("SplFileInfo", "isReadable", run_info_is_readable),
    ("SplFileInfo", "isExecutable", run_info_is_executable),
    ("SplFileInfo", "isFile", run_info_is_file),
    ("SplFileInfo", "isDir", run_info_is_dir),
    ("SplFileInfo", "isLink", run_info_is_link),
    ("SplFileInfo", "getLinkTarget", run_info_get_link_target),
    ("SplFileInfo", "getRealPath", run_info_get_real_path),
    ("SplFileInfo", "getFileInfo", run_info_get_file_info),
    ("SplFileInfo", "getPathInfo", run_info_get_path_info),
    ("SplFileInfo", "setFileClass", run_info_set_file_class),
    ("SplFileInfo", "setInfoClass", run_info_set_info_class),
    ("SplFileInfo", "__toString", run_info_to_string),
    ("SplFileInfo", "__debugInfo", run_info_debug_info),
    ("SplFileInfo", "_bad_state_ex", run_info_bad_state),
];

/// Which built-in class an object's data was made for: it decides how
/// `foreach` iterates the object (php-src's `get_iterator` of each class)
/// and whether it can be cloned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileClassKind {
    FileInfo,
    /// `DirectoryIterator`: `foreach` gives the object itself, keyed by
    /// position.
    DirectoryIterator,
    /// `FilesystemIterator` and `RecursiveDirectoryIterator`: `foreach`
    /// follows the `CURRENT_AS_*` and `KEY_AS_*` flags.
    FilesystemIterator,
    /// `GlobIterator`: as `FilesystemIterator`, and it can't be cloned.
    GlobIterator,
    /// `SplFileObject`: an iterator through its methods; it can't be
    /// cloned.
    FileObject,
}

/// An open directory (php-src's directory stream): its entries, read one
/// at a time. A `glob://` stream lists the matches of the pattern, and
/// keeps the directory of the match it read last.
#[derive(Clone)]
pub(crate) struct DirectoryListing {
    file_access: Rc<dyn FileAccess>,
    /// The directory, read again on a rewind as `rewinddir(3)` does.
    directory_path: Vec<u8>,
    is_glob: bool,
    /// A wrapper's directory (`phar://`): its names were read when it was
    /// opened, and a rewind starts them again.
    is_wrapper: bool,
    /// The entry names (`.` and `..` first, then the directory's names in
    /// the order the tree keeps them), or the glob's matching paths.
    entry_items: Vec<Vec<u8>>,
    read_position: usize,
    /// The directory of the glob match read last (php-src's
    /// `php_glob_stream_get_path()`).
    glob_path: Option<Vec<u8>>,
}

impl DirectoryListing {
    pub(crate) fn is_glob_listing(&self) -> bool {
        self.is_glob
    }

    pub(crate) fn count_entry_items(&self) -> usize {
        self.entry_items.len()
    }

    /// The next entry's name, as `readdir(3)` gives it.
    fn read_next_entry(&mut self) -> Option<Vec<u8>> {
        if self.read_position < self.entry_items.len() {
            let entry_path = self.entry_items[self.read_position].clone();
            self.read_position += 1;
            if !self.is_glob {
                return Some(entry_path);
            }
            let (glob_path, entry_name) = split_glob_path(&entry_path);
            self.glob_path = Some(glob_path);
            return Some(entry_name);
        }
        self.read_position = self.entry_items.len();
        if self.is_glob {
            self.glob_path = None;
        }
        None
    }

    /// Back to the first entry; a directory is listed again.
    pub(crate) fn rewind_listing(&mut self) {
        self.read_position = 0;
        if self.is_glob {
            self.glob_path = None;
            return;
        }
        if self.is_wrapper {
            return;
        }
        self.entry_items = self
            .file_access
            .read_directory_names(Path::new(OsStr::from_bytes(&self.directory_path)))
            .map(add_dot_entries)
            .unwrap_or_default();
    }
}

/// php-src's `spl_filesystem_object`, for every class of this module.
pub(crate) struct FileState {
    /// php-src's `SPL_FS_DIR`: the object was opened as a directory.
    pub(crate) is_directory: bool,
    /// php-src's `path`: the directory part of the file name, or the
    /// directory an iterator was opened on.
    pub(crate) base_path: Option<Vec<u8>>,
    /// The whole path; an iterator builds it for the current entry when
    /// asked.
    pub(crate) file_name: Option<Vec<u8>>,
    pub(crate) iterator_flags: i64,
    /// The class `getFileInfo()` and `getPathInfo()` make.
    pub(crate) info_class: PhpString,
    /// The class `openFile()` makes.
    pub(crate) file_class: PhpString,
    /// `None` until a directory is opened (php-src's `dirp`).
    pub(crate) directory_listing: Option<DirectoryListing>,
    /// The current entry's name; empty past the last one.
    pub(crate) entry_name: Vec<u8>,
    /// `RecursiveDirectoryIterator`'s path below the first directory.
    pub(crate) sub_path: Option<Vec<u8>>,
    pub(crate) entry_index: i64,
    /// An `SplFileObject`'s open file (php-src's `SPL_FS_FILE`).
    pub(crate) open_file: Option<crate::file_object::OpenFileState>,
}

impl FileState {
    fn create_state() -> Self {
        FileState {
            is_directory: false,
            base_path: None,
            file_name: None,
            iterator_flags: 0,
            info_class: PhpString::from("SplFileInfo"),
            file_class: PhpString::from("SplFileObject"),
            directory_listing: None,
            entry_name: Vec::new(),
            sub_path: None,
            entry_index: 0,
            open_file: None,
        }
    }

    /// php-src's `spl_filesystem_object_get_path()`.
    pub(crate) fn get_base_path(&self) -> Option<Vec<u8>> {
        if self.is_directory
            && let Some(directory_listing) = &self.directory_listing
            && directory_listing.is_glob
        {
            return directory_listing
                .glob_path
                .clone()
                .filter(|glob_path| !glob_path.is_empty());
        }
        self.base_path.clone()
    }

    /// php-src's `spl_filesystem_object_get_file_name()`: makes sure the
    /// file name is known.
    pub(crate) fn compute_file_name(&mut self) -> Result<(), NativeError> {
        if self.file_name.is_some() {
            return Ok(());
        }
        if !self.is_directory {
            return Err(create_uninitialized_error());
        }
        let mut file_name = match self.get_base_path() {
            Some(base_path) => {
                let mut joined_path = base_path;
                joined_path.push(b'/');
                joined_path
            }
            None => Vec::new(),
        };
        file_name.extend_from_slice(&self.entry_name);
        self.file_name = Some(file_name);
        Ok(())
    }

    /// The file name, made known first (php-src's callers of
    /// `spl_filesystem_object_get_file_name()` then read `file_name`).
    pub(crate) fn read_file_name(&mut self) -> Result<Vec<u8>, NativeError> {
        self.compute_file_name()?;
        Ok(self.file_name.clone().unwrap_or_default())
    }

    /// php-src's `spl_filesystem_object_get_pathname()`.
    pub(crate) fn read_path_name(&mut self) -> Option<Vec<u8>> {
        if !self.is_directory {
            return self.file_name.clone();
        }
        if self.entry_name.is_empty() {
            return None;
        }
        let _ = self.compute_file_name();
        self.file_name.clone()
    }

    /// The file name without its directory part (what `getFilename()`
    /// gives for an `SplFileInfo`).
    fn find_short_name(&self) -> Vec<u8> {
        let file_name = self.file_name.clone().unwrap_or_default();
        match self.get_base_path() {
            Some(base_path) if !base_path.is_empty() && base_path.len() < file_name.len() => {
                file_name[base_path.len() + 1..].to_vec()
            }
            _ => file_name,
        }
    }

    /// php-src's `spl_filesystem_info_set_filename()`: trailing slashes
    /// go, and the path is everything before the last slash.
    pub(crate) fn set_info_file_name(&mut self, path_bytes: &[u8]) {
        let mut path_length = path_bytes.len();
        while path_length > 1 && path_bytes[path_length - 1] == b'/' {
            path_length -= 1;
        }
        self.file_name = Some(path_bytes[..path_length].to_vec());
        while path_length > 1 && path_bytes[path_length - 1] != b'/' {
            path_length -= 1;
        }
        path_length = path_length.saturating_sub(1);
        self.base_path = Some(path_bytes[..path_length].to_vec());
    }

    /// php-src's `spl_filesystem_dir_read()`: the next entry, or none.
    pub(crate) fn read_directory_entry(&mut self) {
        self.file_name = None;
        self.entry_name = self
            .directory_listing
            .as_mut()
            .and_then(DirectoryListing::read_next_entry)
            .unwrap_or_default();
    }

    /// The next entry, past `.` and `..` with `SKIP_DOTS`.
    pub(crate) fn read_entry_skipping_dots(&mut self) {
        let does_skip_dots = self.iterator_flags & SKIP_DOTS_FLAG != 0;
        loop {
            self.read_directory_entry();
            if !does_skip_dots || !is_dot_name(&self.entry_name) {
                return;
            }
        }
    }

    /// Back to the first entry: `rewinddir(3)`, then the first read.
    pub(crate) fn rewind_directory(&mut self, does_skip_dots: bool) {
        self.entry_index = 0;
        if let Some(directory_listing) = self.directory_listing.as_mut() {
            directory_listing.rewind_listing();
        }
        if does_skip_dots {
            self.read_entry_skipping_dots();
        } else {
            self.read_directory_entry();
        }
    }

    /// The rest of php-src's `spl_filesystem_dir_open()` once the
    /// directory is open (or failed to open).
    pub(crate) fn apply_opened_directory(
        &mut self,
        path_bytes: &[u8],
        directory_listing: Option<DirectoryListing>,
    ) {
        self.is_directory = true;
        self.directory_listing = directory_listing;
        let path_length = if path_bytes.len() > 1 && path_bytes.ends_with(b"/") {
            path_bytes.len() - 1
        } else {
            path_bytes.len()
        };
        self.base_path = Some(path_bytes[..path_length].to_vec());
        self.entry_index = 0;
        if self.directory_listing.is_none() {
            self.entry_name.clear();
        } else {
            self.read_entry_skipping_dots();
        }
    }
}

/// The Rust data of an `SplFileInfo` or directory iterator object.
pub(crate) struct FilePayload {
    pub(crate) class_kind: FileClassKind,
    pub(crate) file_state: RefCell<FileState>,
}

impl ObjectPayload for FilePayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    /// php-src's `spl_filesystem_object_clone()`: a directory is opened
    /// again and read up to the same position; the sub path isn't kept.
    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        let source_state = self.file_state.borrow();
        let mut cloned_state = FileState::create_state();
        cloned_state.iterator_flags = source_state.iterator_flags;
        cloned_state.info_class = source_state.info_class.clone();
        cloned_state.file_class = source_state.file_class.clone();
        if source_state.is_directory {
            let mut directory_listing = source_state.directory_listing.clone();
            if let Some(directory_listing) = directory_listing.as_mut() {
                directory_listing.rewind_listing();
            }
            let source_path = source_state.base_path.clone().unwrap_or_default();
            cloned_state.apply_opened_directory(&source_path, directory_listing);
            for _ in 0..source_state.entry_index {
                cloned_state.read_entry_skipping_dots();
            }
            cloned_state.entry_index = source_state.entry_index;
        } else {
            cloned_state.base_path = source_state.base_path.clone();
            cloned_state.file_name = source_state.file_name.clone();
        }
        Some(Rc::new(FilePayload {
            class_kind: self.class_kind,
            file_state: RefCell::new(cloned_state),
        }))
    }

    fn is_uncloneable(&self) -> bool {
        matches!(
            self.class_kind,
            FileClassKind::GlobIterator | FileClassKind::FileObject
        )
    }

    fn create_iteration_payload(
        &self,
        object_handle: &ObjectHandle,
    ) -> Option<Rc<dyn ObjectPayload>> {
        match self.class_kind {
            FileClassKind::FileInfo | FileClassKind::FileObject => None,
            FileClassKind::DirectoryIterator => Some(create_directory_cursor(object_handle, false)),
            FileClassKind::FilesystemIterator | FileClassKind::GlobIterator => {
                Some(create_directory_cursor(object_handle, true))
            }
        }
    }
}

fn make_file_payload(class_kind: FileClassKind) -> Rc<dyn ObjectPayload> {
    Rc::new(FilePayload {
        class_kind,
        file_state: RefCell::new(FileState::create_state()),
    })
}

fn create_info_payload() -> Rc<dyn ObjectPayload> {
    make_file_payload(FileClassKind::FileInfo)
}

fn create_directory_payload() -> Rc<dyn ObjectPayload> {
    make_file_payload(FileClassKind::DirectoryIterator)
}

fn create_filesystem_payload() -> Rc<dyn ObjectPayload> {
    make_file_payload(FileClassKind::FilesystemIterator)
}

fn create_glob_payload() -> Rc<dyn ObjectPayload> {
    make_file_payload(FileClassKind::GlobIterator)
}

fn create_file_object_payload() -> Rc<dyn ObjectPayload> {
    make_file_payload(FileClassKind::FileObject)
}

/// The file data of an object of one of this module's classes.
pub(crate) fn read_file_payload(object_handle: &ObjectHandle) -> Option<Rc<dyn ObjectPayload>> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<FilePayload>())
}

pub(crate) fn downcast_file_payload(native_payload: &Rc<dyn ObjectPayload>) -> &FilePayload {
    native_payload
        .as_any()
        .downcast_ref::<FilePayload>()
        .expect("read_file_payload keeps only file payloads")
}

/// `$this` and its file data, for a constructor, `__toString()` and
/// `__debugInfo()`.
pub(crate) fn read_this_payload(
    native_context: &mut dyn NativeContext,
) -> Result<(ObjectHandle, Rc<dyn ObjectPayload>), NativeError> {
    let this_object = crate::read_this_object(native_context)?;
    let native_payload = read_file_payload(&this_object).ok_or_else(create_uninitialized_error)?;
    Ok((this_object, native_payload))
}

/// `$this` and its file data, for a method: a `GlobIterator` or an
/// `SplFileObject` whose constructor didn't open it can't be used
/// (php-src's `spl_filesystem_object_get_method_check()`).
pub(crate) fn read_this_file(
    native_context: &mut dyn NativeContext,
) -> Result<(ObjectHandle, Rc<dyn ObjectPayload>), NativeError> {
    let (this_object, native_payload) = read_this_payload(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    let is_unopened = match file_payload.class_kind {
        FileClassKind::GlobIterator => file_payload.file_state.borrow().directory_listing.is_none(),
        FileClassKind::FileObject => file_payload.file_state.borrow().open_file.is_none(),
        _ => false,
    };
    if is_unopened {
        return Err(NativeError::create_throw(
            "Error",
            "The parent constructor was not called: the object is in an invalid state",
        ));
    }
    Ok((this_object, native_payload))
}

pub(crate) fn create_uninitialized_error() -> NativeError {
    NativeError::create_throw("Error", "Object not initialized")
}

pub(crate) fn is_dot_name(entry_name: &[u8]) -> bool {
    entry_name == b"." || entry_name == b".."
}

/// `.` and `..`, then the names: `readdir(3)` gives the dot entries first
/// on the usual file systems.
fn add_dot_entries(name_items: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    let mut entry_items = Vec::with_capacity(name_items.len() + 2);
    entry_items.push(b".".to_vec());
    entry_items.push(b"..".to_vec());
    entry_items.extend(name_items);
    entry_items
}

/// php-src's `php_glob_stream_path_split()`: the directory of a match
/// (without its last slash, unless it is the root) and its last part.
fn split_glob_path(match_path: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let name_start = match_path
        .iter()
        .rposition(|path_byte| *path_byte == b'/')
        .map_or(0, |slash_index| slash_index + 1);
    let path_length = if name_start > 1 {
        name_start - 1
    } else {
        name_start
    };
    (
        match_path[..path_length].to_vec(),
        match_path[name_start..].to_vec(),
    )
}

/// Opens a directory, or the matches of a `glob://` pattern, as
/// php-src's `php_stream_opendir()` does; the error is the warning's
/// reason.
pub(crate) fn open_directory_listing(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
) -> Result<DirectoryListing, String> {
    let file_access = native_context.get_file_access();
    if let Some(glob_pattern) = path_bytes.strip_prefix(b"glob://") {
        let glob_value = native_context
            .call_value(
                &PhpValue::from("glob"),
                vec![make_string_value(glob_pattern)],
            )
            .map_err(|_| "operation failed".to_string())?;
        let PhpValue::Array(match_array) = glob_value else {
            return Err("operation failed".to_string());
        };
        let entry_items: Vec<Vec<u8>> = match_array
            .iterate_entry_items()
            .map(|(_, match_value)| match match_value.resolve_reference() {
                PhpValue::String(match_path) => match_path.get_byte_slice().to_vec(),
                _ => Vec::new(),
            })
            .collect();
        let glob_path = split_glob_path(entry_items.first().map_or(glob_pattern, Vec::as_slice)).0;
        nphp_ext_api::php_stream::consume_stream_id();
        return Ok(DirectoryListing {
            file_access,
            directory_path: glob_pattern.to_vec(),
            is_glob: true,
            is_wrapper: false,
            entry_items,
            read_position: 0,
            glob_path: Some(glob_path),
        });
    }
    if let Some(listing_result) =
        nphp_ext_api::php_stream::read_wrapper_directory(native_context, path_bytes)
    {
        let entry_items = listing_result.map_err(Option::unwrap_or_default)?;
        return Ok(DirectoryListing {
            file_access,
            directory_path: path_bytes.to_vec(),
            is_glob: false,
            is_wrapper: true,
            entry_items,
            read_position: 0,
            glob_path: None,
        });
    }
    let name_items = file_access
        .read_directory_names(Path::new(OsStr::from_bytes(path_bytes)))
        .map_err(|io_error| describe_io_error(&io_error))?;
    // php-src opens the directory as a stream.
    nphp_ext_api::php_stream::consume_stream_id();
    Ok(DirectoryListing {
        file_access,
        directory_path: path_bytes.to_vec(),
        is_glob: false,
        is_wrapper: false,
        entry_items: add_dot_entries(name_items),
        read_position: 0,
        glob_path: None,
    })
}

/// The message of an OS error, as C's `strerror()` writes it.
pub(crate) fn describe_io_error(io_error: &std::io::Error) -> String {
    let error_text = io_error.to_string();
    match error_text.rfind(" (os error ") {
        Some(suffix_start) => error_text[..suffix_start].to_string(),
        None => error_text,
    }
}

/// php-src's `php_basename()`: the last part of a path, without the
/// suffix when it ends with it.
pub(crate) fn find_base_name(path_bytes: &[u8], suffix_bytes: &[u8]) -> Vec<u8> {
    let mut name_end = path_bytes.len();
    while name_end > 0 && path_bytes[name_end - 1] == b'/' {
        name_end -= 1;
    }
    let name_start = path_bytes[..name_end]
        .iter()
        .rposition(|path_byte| *path_byte == b'/')
        .map_or(0, |slash_index| slash_index + 1);
    let mut base_name = &path_bytes[name_start..name_end];
    if !suffix_bytes.is_empty()
        && base_name.len() > suffix_bytes.len()
        && base_name.ends_with(suffix_bytes)
    {
        base_name = &base_name[..base_name.len() - suffix_bytes.len()];
    }
    base_name.to_vec()
}

/// The extension of a name's last part: what follows its last dot.
pub(crate) fn find_extension(name_bytes: &[u8]) -> Vec<u8> {
    let base_name = find_base_name(name_bytes, b"");
    match base_name.iter().rposition(|name_byte| *name_byte == b'.') {
        Some(dot_index) => base_name[dot_index + 1..].to_vec(),
        None => Vec::new(),
    }
}

/// php-src's `zend_dirname()`: the path without its last part.
fn find_dir_name(path_bytes: &[u8]) -> Vec<u8> {
    let mut path_end = path_bytes.len();
    while path_end > 0 && path_bytes[path_end - 1] == b'/' {
        path_end -= 1;
    }
    if path_end == 0 {
        return b"/".to_vec();
    }
    while path_end > 0 && path_bytes[path_end - 1] != b'/' {
        path_end -= 1;
    }
    if path_end == 0 {
        return b".".to_vec();
    }
    while path_end > 0 && path_bytes[path_end - 1] == b'/' {
        path_end -= 1;
    }
    if path_end == 0 {
        return b"/".to_vec();
    }
    path_bytes[..path_end].to_vec()
}

/// A path parameter (php-src's `P`): a `ValueError` for a NUL byte.
pub(crate) fn read_path_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> Result<Vec<u8>, NativeError> {
    let path_text = native_context.read_string_argument(parameter_index);
    if path_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            parameter_name,
            "must not contain any null bytes",
        ));
    }
    Ok(path_text.get_byte_slice().to_vec())
}

/// Whether the class (a declared name) is `base_name` or one of its
/// subclasses.
fn is_class_derived(
    native_context: &mut dyn NativeContext,
    class_name: &PhpString,
    base_name: &str,
) -> bool {
    if class_name
        .get_byte_slice()
        .eq_ignore_ascii_case(base_name.as_bytes())
    {
        return true;
    }
    let class_relation = native_context
        .get_engine_inspector()
        .find_class_relation(&class_name.convert_to_lossy_text())
        .unwrap_or_default();
    class_relation
        .parent_name_items
        .iter()
        .chain(class_relation.interface_name_items.iter())
        .any(|related_name| {
            related_name
                .get_byte_slice()
                .eq_ignore_ascii_case(base_name.as_bytes())
        })
}

/// A class name parameter as php-src's `C` (or `C!`) reads it: the
/// declared name of an existing class derived from `base_name` when one
/// is given; `None` for null.
fn read_class_argument(
    native_context: &mut dyn NativeContext,
    parameter_name: &str,
    base_name: Option<&str>,
    allows_null: bool,
) -> Result<Option<PhpString>, NativeError> {
    let class_value = native_context.read_argument(0);
    let PhpValue::String(given_name) = class_value else {
        return Ok(None);
    };
    let found_name = native_context.find_class_name(&given_name.convert_to_lossy_text(), true);
    let null_text = if allows_null { " or null" } else { "" };
    let error_text = match (&found_name, base_name) {
        (Some(found_name), Some(base_name))
            if is_class_derived(native_context, found_name, base_name) =>
        {
            return Ok(Some(found_name.clone()));
        }
        (Some(found_name), None) => return Ok(Some(found_name.clone())),
        (_, Some(base_name)) => format!(
            "must be a class name derived from {base_name}{null_text}, {} given",
            found_name
                .as_ref()
                .unwrap_or(&given_name)
                .convert_to_lossy_text()
        ),
        (None, None) => format!(
            "must be a valid class name{null_text}, {} given",
            given_name.convert_to_lossy_text()
        ),
    };
    Err(native_context.create_argument_error("TypeError", 1, parameter_name, &error_text))
}

/// Whether the object's constructor is `SplFileInfo`'s own, which
/// php-src skips, setting the file name directly.
fn has_info_constructor(
    native_context: &mut dyn NativeContext,
    info_object: &ObjectHandle,
) -> bool {
    native_context.is_internal_method(info_object, "__construct")
        && !native_context.is_instance_of(info_object, "DirectoryIterator")
}

/// php-src's `spl_filesystem_object_create_type()` for an info object:
/// a new object of the class (the info class by default) for the
/// source's file name.
pub(crate) fn create_info_from_source(
    native_context: &mut dyn NativeContext,
    source_payload: &FilePayload,
    class_name: Option<PhpString>,
) -> NativeResult {
    let info_class = {
        let source_state = source_payload.file_state.borrow();
        if source_state.is_directory && source_state.entry_name.is_empty() {
            return Err(NativeError::create_throw(
                "RuntimeException",
                "Could not open file",
            ));
        }
        class_name.unwrap_or_else(|| source_state.info_class.clone())
    };
    let info_object = native_context.create_bare_object(&info_class.convert_to_lossy_text())?;
    let (file_name, base_path) = {
        let mut source_state = source_payload.file_state.borrow_mut();
        let file_name = source_state.read_file_name()?;
        (file_name, source_state.get_base_path())
    };
    if has_info_constructor(native_context, &info_object) {
        if let Some(info_payload) = read_file_payload(&info_object) {
            let mut info_state = downcast_file_payload(&info_payload).file_state.borrow_mut();
            info_state.file_name = Some(file_name);
            info_state.base_path = base_path;
        }
    } else {
        native_context.call_method(
            &info_object,
            "__construct",
            vec![make_string_value(&file_name)],
        )?;
    }
    Ok(PhpValue::Object(info_object))
}

/// php-src's `spl_filesystem_object_create_info()`: a new object of the
/// class for a path.
fn create_info_from_path(
    native_context: &mut dyn NativeContext,
    class_name: &PhpString,
    path_bytes: &[u8],
) -> NativeResult {
    let info_object = native_context.create_bare_object(&class_name.convert_to_lossy_text())?;
    if has_info_constructor(native_context, &info_object) {
        if let Some(info_payload) = read_file_payload(&info_object) {
            downcast_file_payload(&info_payload)
                .file_state
                .borrow_mut()
                .set_info_file_name(path_bytes);
        }
    } else {
        native_context.call_method(
            &info_object,
            "__construct",
            vec![make_string_value(path_bytes)],
        )?;
    }
    Ok(PhpValue::Object(info_object))
}

/// `SplFileInfo::__construct(string $filename)`.
fn run_info_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_bytes = read_path_argument(native_context, 0, "filename")?;
    let (_, native_payload) = read_this_payload(native_context)?;
    downcast_file_payload(&native_payload)
        .file_state
        .borrow_mut()
        .set_info_file_name(&path_bytes);
    Ok(PhpValue::Null)
}

/// Runs `read_part` on `$this`'s state.
fn read_this_state<ResultType>(
    native_context: &mut dyn NativeContext,
    read_part: impl FnOnce(&mut FileState) -> Result<ResultType, NativeError>,
) -> Result<ResultType, NativeError> {
    let (_, native_payload) = read_this_file(native_context)?;
    let mut file_state = downcast_file_payload(&native_payload)
        .file_state
        .borrow_mut();
    read_part(&mut file_state)
}

fn run_info_get_path(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_state(native_context, |file_state| {
        Ok(make_string_value(
            &file_state.get_base_path().unwrap_or_default(),
        ))
    })
}

/// The short name of an `SplFileInfo` that has a file name.
fn read_short_name(file_state: &mut FileState) -> Result<Vec<u8>, NativeError> {
    if file_state.file_name.is_none() {
        return Err(create_uninitialized_error());
    }
    Ok(file_state.find_short_name())
}

fn run_info_get_filename(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_state(native_context, |file_state| {
        Ok(make_string_value(&read_short_name(file_state)?))
    })
}

fn run_info_get_extension(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_state(native_context, |file_state| {
        Ok(make_string_value(&find_extension(&read_short_name(
            file_state,
        )?)))
    })
}

fn run_info_get_basename(native_context: &mut dyn NativeContext) -> NativeResult {
    let suffix_text = native_context.read_string_argument(0);
    read_this_state(native_context, |file_state| {
        Ok(make_string_value(&find_base_name(
            &read_short_name(file_state)?,
            suffix_text.get_byte_slice(),
        )))
    })
}

fn run_info_get_pathname(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_state(native_context, |file_state| {
        Ok(make_string_value(
            &file_state.read_path_name().unwrap_or_default(),
        ))
    })
}

/// `__toString()`, an alias of `getPathname()`.
fn run_info_to_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_payload(native_context)?;
    let path_name = downcast_file_payload(&native_payload)
        .file_state
        .borrow_mut()
        .read_path_name();
    Ok(make_string_value(&path_name.unwrap_or_default()))
}

/// What a file test of php-src's `php_stat()` reads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StatQuery {
    PermissionBits,
    InodeNumber,
    FileSize,
    OwnerId,
    GroupId,
    AccessTime,
    ModifyTime,
    ChangeTime,
    FileType,
    WriteAccess,
    ReadAccess,
    ExecuteAccess,
    IsPlainFile,
    IsDirectory,
    IsLink,
}

/// php-src's `FileInfoFunction`: `php_stat()` on the file name, with a
/// failure's warning thrown as a `RuntimeException`.
fn query_file_stat(native_context: &mut dyn NativeContext, stat_query: StatQuery) -> NativeResult {
    let file_name = read_this_state(native_context, FileState::read_file_name)?;
    if file_name.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    let file_access = native_context.get_file_access();
    let file_path = Path::new(OsStr::from_bytes(&file_name));
    let access_mode = match stat_query {
        StatQuery::WriteAccess => Some(AccessMode::WriteAccess),
        StatQuery::ReadAccess => Some(AccessMode::ReadAccess),
        StatQuery::ExecuteAccess => Some(AccessMode::ExecuteAccess),
        _ => None,
    };
    let is_link_query = matches!(stat_query, StatQuery::FileType | StatQuery::IsLink);
    let wrapper_status =
        nphp_ext_api::php_stream::stat_wrapper_path(native_context, &file_name, is_link_query);
    if let Some(access_mode) = access_mode {
        return Ok(PhpValue::Bool(match &wrapper_status {
            Some(file_status) => file_status.as_ref().is_some_and(|file_metadata| {
                nphp_ext_api::php_stream::check_status_access(file_metadata, access_mode)
            }),
            None => file_access.check_path_access(file_path, access_mode),
        }));
    }
    let metadata_result = match wrapper_status {
        Some(file_status) => {
            file_status.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
        }
        None => file_access.read_file_metadata(file_path, !is_link_query),
    };
    let file_metadata = match metadata_result {
        Ok(file_metadata) => file_metadata,
        Err(_) => {
            if matches!(
                stat_query,
                StatQuery::IsPlainFile | StatQuery::IsDirectory | StatQuery::IsLink
            ) {
                return Ok(PhpValue::Bool(false));
            }
            return Err(NativeError::create_throw(
                "RuntimeException",
                format!(
                    "{}(): {}stat failed for {}",
                    native_context.get_function_name(),
                    if is_link_query { "L" } else { "" },
                    String::from_utf8_lossy(&file_name)
                ),
            ));
        }
    };
    Ok(match stat_query {
        StatQuery::PermissionBits => PhpValue::Int(i64::from(file_metadata.file_mode)),
        StatQuery::InodeNumber => PhpValue::Int(file_metadata.inode_number as i64),
        StatQuery::FileSize => PhpValue::Int(file_metadata.file_size as i64),
        StatQuery::OwnerId => PhpValue::Int(i64::from(file_metadata.user_id)),
        StatQuery::GroupId => PhpValue::Int(i64::from(file_metadata.group_id)),
        StatQuery::AccessTime => PhpValue::Int(file_metadata.access_time),
        StatQuery::ModifyTime => PhpValue::Int(file_metadata.modify_time),
        StatQuery::ChangeTime => PhpValue::Int(file_metadata.change_time),
        StatQuery::IsPlainFile => PhpValue::Bool(file_metadata.file_kind == FileKind::PlainFile),
        StatQuery::IsDirectory => {
            PhpValue::Bool(file_metadata.file_kind == FileKind::DirectoryNode)
        }
        StatQuery::IsLink => PhpValue::Bool(file_metadata.file_kind == FileKind::SymbolicLink),
        _ => PhpValue::from(match file_metadata.file_kind {
            FileKind::SymbolicLink => "link",
            FileKind::DirectoryNode => "dir",
            FileKind::PlainFile => "file",
            FileKind::NamedPipe => "fifo",
            FileKind::CharDevice => "char",
            FileKind::BlockDevice => "block",
            FileKind::UnixSocket => "socket",
            FileKind::UnknownKind => "unknown",
        }),
    })
}

fn run_info_get_perms(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::PermissionBits)
}

fn run_info_get_inode(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::InodeNumber)
}

fn run_info_get_size(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::FileSize)
}

fn run_info_get_owner(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::OwnerId)
}

fn run_info_get_group(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::GroupId)
}

fn run_info_get_access_time(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::AccessTime)
}

fn run_info_get_modify_time(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::ModifyTime)
}

fn run_info_get_change_time(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::ChangeTime)
}

fn run_info_get_type(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::FileType)
}

fn run_info_is_writable(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::WriteAccess)
}

fn run_info_is_readable(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::ReadAccess)
}

fn run_info_is_executable(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::ExecuteAccess)
}

fn run_info_is_file(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::IsPlainFile)
}

fn run_info_is_dir(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::IsDirectory)
}

fn run_info_is_link(native_context: &mut dyn NativeContext) -> NativeResult {
    query_file_stat(native_context, StatQuery::IsLink)
}

/// `getLinkTarget()`: `readlink(2)`; a failure throws a
/// `RuntimeException`.
fn run_info_get_link_target(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = read_this_state(native_context, FileState::read_file_name)?;
    if file_name.is_empty() {
        native_context.report_warning("No such file or directory");
        return Ok(PhpValue::Bool(false));
    }
    let link_result = native_context
        .get_file_access()
        .read_link_target(Path::new(OsStr::from_bytes(&file_name)));
    match link_result {
        Ok(target_path) => Ok(make_string_value(target_path.as_os_str().as_bytes())),
        Err(io_error) => Err(NativeError::create_throw(
            "RuntimeException",
            format!(
                "Unable to read link {}, error: {}",
                String::from_utf8_lossy(&file_name),
                describe_io_error(&io_error)
            ),
        )),
    }
}

/// `getRealPath()`: `realpath(3)` of the file name, or false.
fn run_info_get_real_path(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = read_this_state(native_context, |file_state| {
        if file_state.is_directory
            && file_state.file_name.is_none()
            && !file_state.entry_name.is_empty()
        {
            file_state.compute_file_name()?;
        }
        Ok(file_state.file_name.clone())
    })?;
    let Some(mut file_name) = file_name else {
        return Ok(PhpValue::Bool(false));
    };
    if file_name.is_empty() {
        file_name = b".".to_vec();
    }
    Ok(
        match native_context
            .get_file_access()
            .canonicalize_path(Path::new(OsStr::from_bytes(&file_name)))
        {
            Ok(real_path) => make_string_value(real_path.as_os_str().as_bytes()),
            Err(_) => PhpValue::Bool(false),
        },
    )
}

/// `getFileInfo(?string $class = null)`: a new info object for this
/// file; the class must derive from the info class.
fn run_info_get_file_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    let info_class = file_payload.file_state.borrow().info_class.clone();
    let class_name = read_class_argument(
        native_context,
        "class",
        Some(&info_class.convert_to_lossy_text()),
        true,
    )?;
    create_info_from_source(native_context, file_payload, class_name)
}

/// `getPathInfo(?string $class = null)`: an info object for the
/// directory of this file, or null when there is no file name.
fn run_info_get_path_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    let class_name = match read_class_argument(native_context, "class", None, true)? {
        Some(class_name) => {
            if !is_class_derived(native_context, &class_name, "SplFileInfo") {
                return Err(native_context.create_argument_error(
                    "TypeError",
                    1,
                    "class",
                    &format!(
                        "must be a class name derived from SplFileInfo or null, {} given",
                        class_name.convert_to_lossy_text()
                    ),
                ));
            }
            class_name
        }
        None => file_payload.file_state.borrow().info_class.clone(),
    };
    let path_name = file_payload.file_state.borrow_mut().read_path_name();
    match path_name {
        Some(path_name) if !path_name.is_empty() => {
            create_info_from_path(native_context, &class_name, &find_dir_name(&path_name))
        }
        _ => Ok(PhpValue::Null),
    }
}

/// `setFileClass(string $class = SplFileObject::class)`.
fn run_info_set_file_class(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file(native_context)?;
    let class_name = read_class_argument(native_context, "class", Some("SplFileObject"), false)?
        .unwrap_or_else(|| PhpString::from("SplFileObject"));
    downcast_file_payload(&native_payload)
        .file_state
        .borrow_mut()
        .file_class = class_name;
    Ok(PhpValue::Null)
}

/// `setInfoClass(string $class = SplFileInfo::class)`.
fn run_info_set_info_class(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file(native_context)?;
    let class_name = read_class_argument(native_context, "class", Some("SplFileInfo"), false)?
        .unwrap_or_else(|| PhpString::from("SplFileInfo"));
    downcast_file_payload(&native_payload)
        .file_state
        .borrow_mut()
        .info_class = class_name;
    Ok(PhpValue::Null)
}

/// `__debugInfo()`: the properties, then `pathName` and `fileName`; an
/// iterator adds `glob` and `subPathName`.
fn run_info_debug_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_payload(native_context)?;
    let mut debug_array = this_object.get_property_table();
    let mut file_state = downcast_file_payload(&native_payload)
        .file_state
        .borrow_mut();
    let mut set_private_entry = |class_name: &str, property_name: &str, entry_value: PhpValue| {
        debug_array.set_value(
            ArrayKey::String(PhpString::from(
                format!("\0{class_name}\0{property_name}").as_str(),
            )),
            entry_value,
        );
    };
    let path_name = file_state.read_path_name().unwrap_or_default();
    set_private_entry("SplFileInfo", "pathName", make_string_value(&path_name));
    if file_state.file_name.is_some() {
        set_private_entry(
            "SplFileInfo",
            "fileName",
            make_string_value(&file_state.find_short_name()),
        );
    }
    if let Some(open_file) = &file_state.open_file {
        set_private_entry(
            "SplFileObject",
            "openMode",
            make_string_value(&open_file.open_mode),
        );
        set_private_entry(
            "SplFileObject",
            "delimiter",
            make_string_value(&[open_file.delimiter_byte]),
        );
        set_private_entry(
            "SplFileObject",
            "enclosure",
            make_string_value(&[open_file.enclosure_byte]),
        );
    }
    if file_state.is_directory {
        let is_glob = file_state
            .directory_listing
            .as_ref()
            .is_some_and(DirectoryListing::is_glob_listing);
        let glob_value = if is_glob {
            make_string_value(&file_state.base_path.clone().unwrap_or_default())
        } else {
            PhpValue::Bool(false)
        };
        set_private_entry("DirectoryIterator", "glob", glob_value);
        set_private_entry(
            "RecursiveDirectoryIterator",
            "subPathName",
            make_string_value(&file_state.sub_path.clone().unwrap_or_default()),
        );
    }
    Ok(PhpValue::Array(debug_array))
}

/// `_bad_state_ex()`, deprecated: it only throws.
fn run_info_bad_state(_native_context: &mut dyn NativeContext) -> NativeResult {
    Err(NativeError::create_throw(
        "Error",
        "The parent constructor was not called: the object is in an invalid state",
    ))
}
