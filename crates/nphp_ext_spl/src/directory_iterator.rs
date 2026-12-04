//! `DirectoryIterator`, `FilesystemIterator`, `RecursiveDirectoryIterator`
//! and `GlobIterator`, ported from php-src's `ext/spl/spl_directory.c`.
//!
//! A directory is listed through the request's `FileAccess` when it is
//! opened and again on each rewind, with `.` and `..` first and then the
//! names in the order the file tree keeps them. `GlobIterator` (and a
//! `glob://` path) lists the matches of `glob()`.
//!
//! `foreach` runs php-src's own iterators: a `DirectoryIterator` gives
//! itself keyed by position, the others follow their `CURRENT_AS_*` and
//! `KEY_AS_*` flags; a subclass that overrides one of the `Iterator`
//! methods is iterated through its methods instead.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::rc::Rc;

use nphp_ext_api::{
    FileKind, InternalIteratorPayload, IterationCursor, NativeContext, NativeContextShortcut,
    NativeError, NativeHandler, NativeResult, ObjectHandle, ObjectPayload, PhpValue,
    make_string_value,
};

use crate::file_info::{
    CURRENT_AS_PATHNAME_FLAG, CURRENT_AS_SELF_FLAG, CURRENT_MODE_MASK, FOLLOW_SYMLINKS_FLAG,
    FileState, KEY_AS_FILENAME_FLAG, KEY_MODE_MASK, OTHER_MODE_MASK, SKIP_DOTS_FLAG,
    create_info_from_source, create_uninitialized_error, downcast_file_payload, find_base_name,
    find_extension, is_dot_name, open_directory_listing, read_file_payload, read_path_argument,
    read_this_file, read_this_payload,
};

pub(crate) const DIRECTORY_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("DirectoryIterator", "__construct", run_directory_construct),
    (
        "DirectoryIterator",
        "getFilename",
        run_directory_get_filename,
    ),
    (
        "DirectoryIterator",
        "getExtension",
        run_directory_get_extension,
    ),
    (
        "DirectoryIterator",
        "getBasename",
        run_directory_get_basename,
    ),
    ("DirectoryIterator", "isDot", run_directory_is_dot),
    ("DirectoryIterator", "rewind", run_directory_rewind),
    ("DirectoryIterator", "valid", run_directory_valid),
    ("DirectoryIterator", "key", run_directory_key),
    ("DirectoryIterator", "current", run_directory_current),
    ("DirectoryIterator", "next", run_directory_next),
    ("DirectoryIterator", "seek", run_directory_seek),
    ("DirectoryIterator", "__toString", run_directory_to_string),
    (
        "FilesystemIterator",
        "__construct",
        run_filesystem_construct,
    ),
    ("FilesystemIterator", "rewind", run_filesystem_rewind),
    ("FilesystemIterator", "key", run_filesystem_key),
    ("FilesystemIterator", "current", run_filesystem_current),
    ("FilesystemIterator", "getFlags", run_filesystem_get_flags),
    ("FilesystemIterator", "setFlags", run_filesystem_set_flags),
    (
        "RecursiveDirectoryIterator",
        "__construct",
        run_filesystem_construct,
    ),
    (
        "RecursiveDirectoryIterator",
        "hasChildren",
        run_recursive_has_children,
    ),
    (
        "RecursiveDirectoryIterator",
        "getChildren",
        run_recursive_get_children,
    ),
    (
        "RecursiveDirectoryIterator",
        "getSubPath",
        run_recursive_get_sub_path,
    ),
    (
        "RecursiveDirectoryIterator",
        "getSubPathname",
        run_recursive_get_sub_pathname,
    ),
    ("GlobIterator", "__construct", run_glob_construct),
    ("GlobIterator", "count", run_glob_count),
];

/// How a `foreach` cursor moves: php-src's iterator of the class, or the
/// object's own methods when a subclass overrides one of them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CursorMode {
    /// Not decided until the first rewind, which can ask the engine.
    NotDecided,
    /// `spl_filesystem_dir_it_funcs`: the object itself, keyed by
    /// position.
    DirectoryItself,
    /// `spl_filesystem_tree_it_funcs`: the flags choose the key and the
    /// value.
    FlagDriven,
    /// `zend_user_it_get_iterator`: the object's methods.
    UserMethods,
}

/// A `foreach` over a directory iterator. It moves the object itself, as
/// php-src's iterators do.
struct DirectoryCursor {
    iterator_object: ObjectHandle,
    is_tree: bool,
    cursor_mode: CursorMode,
    /// The value for the current position (php-src's
    /// `iterator->current`), made once.
    cached_value: Option<PhpValue>,
}

impl DirectoryCursor {
    /// Runs `cursor_action` on the iterated object's state.
    fn update_file_state<ResultType>(
        &self,
        cursor_action: impl FnOnce(&mut FileState) -> ResultType,
    ) -> Result<ResultType, NativeError> {
        let native_payload =
            read_file_payload(&self.iterator_object).ok_or_else(create_uninitialized_error)?;
        let mut file_state = downcast_file_payload(&native_payload)
            .file_state
            .borrow_mut();
        Ok(cursor_action(&mut file_state))
    }

    fn decide_cursor_mode(&mut self, native_context: &mut dyn NativeContext) {
        if self.cursor_mode != CursorMode::NotDecided {
            return;
        }
        let is_overridden =
            ["rewind", "valid", "key", "current", "next"]
                .iter()
                .any(|method_name| {
                    !native_context.is_internal_method(&self.iterator_object, method_name)
                });
        self.cursor_mode = if is_overridden {
            CursorMode::UserMethods
        } else if self.is_tree {
            CursorMode::FlagDriven
        } else {
            CursorMode::DirectoryItself
        };
    }
}

impl IterationCursor for DirectoryCursor {
    fn rewind_cursor(&mut self, native_context: &mut dyn NativeContext) -> Result<(), NativeError> {
        self.decide_cursor_mode(native_context);
        self.cached_value = None;
        match self.cursor_mode {
            CursorMode::UserMethods => {
                native_context.call_method(&self.iterator_object, "rewind", Vec::new())?;
            }
            cursor_mode => {
                let does_skip_dots = cursor_mode == CursorMode::FlagDriven;
                self.update_file_state(|file_state| {
                    let does_skip_dots =
                        does_skip_dots && file_state.iterator_flags & SKIP_DOTS_FLAG != 0;
                    file_state.rewind_directory(does_skip_dots);
                })?;
            }
        }
        Ok(())
    }

    fn is_cursor_valid(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<bool, NativeError> {
        if self.cursor_mode == CursorMode::UserMethods {
            let valid_value =
                native_context.call_method(&self.iterator_object, "valid", Vec::new())?;
            return Ok(native_context.convert_to_bool(&valid_value));
        }
        self.update_file_state(|file_state| !file_state.entry_name.is_empty())
    }

    fn read_cursor_value(&mut self, native_context: &mut dyn NativeContext) -> NativeResult {
        if let Some(cached_value) = &self.cached_value {
            return Ok(cached_value.clone());
        }
        let current_value = match self.cursor_mode {
            CursorMode::UserMethods => native_context
                .call_method(&self.iterator_object, "current", Vec::new())?
                .resolve_reference(),
            CursorMode::FlagDriven => read_tree_value(native_context, &self.iterator_object)?,
            _ => PhpValue::Object(self.iterator_object.clone()),
        };
        self.cached_value = Some(current_value.clone());
        Ok(current_value)
    }

    fn read_cursor_key(&mut self, native_context: &mut dyn NativeContext) -> NativeResult {
        match self.cursor_mode {
            CursorMode::UserMethods => {
                native_context.call_method(&self.iterator_object, "key", Vec::new())
            }
            CursorMode::FlagDriven => self.update_file_state(read_tree_key)?,
            _ => self.update_file_state(|file_state| PhpValue::Int(file_state.entry_index)),
        }
    }

    fn move_cursor_forward(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        self.cached_value = None;
        match self.cursor_mode {
            CursorMode::UserMethods => {
                native_context.call_method(&self.iterator_object, "next", Vec::new())?;
            }
            cursor_mode => {
                let is_tree = cursor_mode == CursorMode::FlagDriven;
                self.update_file_state(|file_state| {
                    file_state.entry_index += 1;
                    if is_tree {
                        file_state.read_entry_skipping_dots();
                    } else {
                        file_state.read_directory_entry();
                    }
                    file_state.file_name = None;
                })?;
            }
        }
        Ok(())
    }
}

/// The data of a `foreach` iterator over a directory iterator object;
/// `is_tree` for `FilesystemIterator` and its subclasses.
pub(crate) fn create_directory_cursor(
    iterator_object: &ObjectHandle,
    is_tree: bool,
) -> Rc<dyn ObjectPayload> {
    InternalIteratorPayload::create_payload(Box::new(DirectoryCursor {
        iterator_object: iterator_object.clone(),
        is_tree,
        cursor_mode: CursorMode::NotDecided,
        cached_value: None,
    }))
}

/// `FilesystemIterator`'s key: the entry's name or its whole path.
fn read_tree_key(file_state: &mut FileState) -> NativeResult {
    if file_state.iterator_flags & KEY_MODE_MASK == KEY_AS_FILENAME_FLAG {
        return Ok(make_string_value(&file_state.entry_name));
    }
    Ok(make_string_value(&file_state.read_file_name()?))
}

/// `FilesystemIterator`'s value: the whole path, a new info object, or
/// the iterator itself.
fn read_tree_value(
    native_context: &mut dyn NativeContext,
    iterator_object: &ObjectHandle,
) -> NativeResult {
    let native_payload =
        read_file_payload(iterator_object).ok_or_else(create_uninitialized_error)?;
    let file_payload = downcast_file_payload(&native_payload);
    let current_mode = file_payload.file_state.borrow().iterator_flags & CURRENT_MODE_MASK;
    match current_mode {
        CURRENT_AS_PATHNAME_FLAG => {
            let file_name = file_payload.file_state.borrow_mut().read_file_name()?;
            Ok(make_string_value(&file_name))
        }
        0 => {
            file_payload.file_state.borrow_mut().compute_file_name()?;
            create_info_from_source(native_context, file_payload, None)
        }
        _ => Ok(PhpValue::Object(iterator_object.clone())),
    }
}

/// php-src's `spl_filesystem_object_construct()`: checks the path, then
/// opens the directory with the flags; a failure throws an
/// `UnexpectedValueException` with the warning's message.
fn construct_directory(
    native_context: &mut dyn NativeContext,
    parameter_name: &str,
    iterator_flags: i64,
    is_glob: bool,
) -> NativeResult {
    let path_bytes = read_path_argument(native_context, 0, parameter_name)?;
    if path_bytes.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            parameter_name,
            "must not be empty",
        ));
    }
    let (_, native_payload) = read_this_payload(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    {
        let mut file_state = file_payload.file_state.borrow_mut();
        if file_state.base_path.is_some() {
            return Err(NativeError::create_throw(
                "Error",
                "Directory object is already initialized",
            ));
        }
        file_state.iterator_flags = iterator_flags;
    }
    let opened_path = if is_glob && !path_bytes.starts_with(b"glob://") {
        [b"glob://".as_slice(), &path_bytes].concat()
    } else {
        path_bytes
    };
    let listing_result = open_directory_listing(native_context, &opened_path);
    let open_error = listing_result.as_ref().err().cloned();
    file_payload
        .file_state
        .borrow_mut()
        .apply_opened_directory(&opened_path, listing_result.ok());
    if let Some(error_reason) = open_error {
        return Err(NativeError::create_throw(
            "UnexpectedValueException",
            format!(
                "{}({}): Failed to open directory: {error_reason}",
                native_context.get_function_name(),
                String::from_utf8_lossy(&opened_path)
            ),
        ));
    }
    Ok(PhpValue::Null)
}

/// `DirectoryIterator::__construct(string $directory)`.
fn run_directory_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_directory(native_context, "directory", CURRENT_AS_SELF_FLAG, false)
}

/// `FilesystemIterator::__construct(string $directory, int $flags = ...)`
/// and `RecursiveDirectoryIterator`'s.
fn run_filesystem_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let iterator_flags = native_context.read_int_argument(1);
    construct_directory(native_context, "directory", iterator_flags, false)
}

/// `GlobIterator::__construct(string $pattern, int $flags = ...)`.
fn run_glob_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let iterator_flags = native_context.read_int_argument(1);
    construct_directory(native_context, "pattern", iterator_flags, true)
}

/// Runs `read_part` on `$this`'s state once the directory is open
/// (php-src's `CHECK_DIRECTORY_ITERATOR_IS_INITIALIZED`).
fn read_open_state<ResultType>(
    native_context: &mut dyn NativeContext,
    read_part: impl FnOnce(&mut FileState) -> Result<ResultType, NativeError>,
) -> Result<ResultType, NativeError> {
    read_any_state(native_context, |file_state| {
        if file_state.directory_listing.is_none() {
            return Err(create_uninitialized_error());
        }
        read_part(file_state)
    })
}

/// Runs `read_part` on `$this`'s state.
fn read_any_state<ResultType>(
    native_context: &mut dyn NativeContext,
    read_part: impl FnOnce(&mut FileState) -> Result<ResultType, NativeError>,
) -> Result<ResultType, NativeError> {
    let (_, native_payload) = read_this_file(native_context)?;
    let mut file_state = downcast_file_payload(&native_payload)
        .file_state
        .borrow_mut();
    read_part(&mut file_state)
}

fn run_directory_get_filename(native_context: &mut dyn NativeContext) -> NativeResult {
    read_open_state(native_context, |file_state| {
        Ok(make_string_value(&file_state.entry_name))
    })
}

/// `__toString()`, an alias of `getFilename()`.
fn run_directory_to_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_payload(native_context)?;
    let file_state = downcast_file_payload(&native_payload).file_state.borrow();
    if file_state.directory_listing.is_none() {
        return Err(create_uninitialized_error());
    }
    Ok(make_string_value(&file_state.entry_name))
}

fn run_directory_get_extension(native_context: &mut dyn NativeContext) -> NativeResult {
    read_open_state(native_context, |file_state| {
        Ok(make_string_value(&find_extension(&file_state.entry_name)))
    })
}

fn run_directory_get_basename(native_context: &mut dyn NativeContext) -> NativeResult {
    let suffix_text = native_context.read_string_argument(0);
    read_open_state(native_context, |file_state| {
        Ok(make_string_value(&find_base_name(
            &file_state.entry_name,
            suffix_text.get_byte_slice(),
        )))
    })
}

fn run_directory_is_dot(native_context: &mut dyn NativeContext) -> NativeResult {
    read_open_state(native_context, |file_state| {
        Ok(PhpValue::Bool(is_dot_name(&file_state.entry_name)))
    })
}

/// `DirectoryIterator::rewind()`: the first entry, even a dot.
fn run_directory_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    read_open_state(native_context, |file_state| {
        file_state.rewind_directory(false);
        Ok(PhpValue::Null)
    })
}

fn run_directory_valid(native_context: &mut dyn NativeContext) -> NativeResult {
    read_open_state(native_context, |file_state| {
        Ok(PhpValue::Bool(!file_state.entry_name.is_empty()))
    })
}

fn run_directory_key(native_context: &mut dyn NativeContext) -> NativeResult {
    read_open_state(native_context, |file_state| {
        Ok(PhpValue::Int(file_state.entry_index))
    })
}

fn run_directory_current(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_this_file(native_context)?;
    read_open_state(native_context, |_| Ok(PhpValue::Object(this_object)))
}

fn run_directory_next(native_context: &mut dyn NativeContext) -> NativeResult {
    read_open_state(native_context, |file_state| {
        file_state.entry_index += 1;
        file_state.read_entry_skipping_dots();
        file_state.file_name = None;
        Ok(PhpValue::Null)
    })
}

/// `seek(int $offset)`: rewinds when the position is past the offset,
/// then calls `valid()` and `next()` until it gets there.
fn run_directory_seek(native_context: &mut dyn NativeContext) -> NativeResult {
    let seek_position = native_context.read_int_argument(0);
    let (this_object, native_payload) = read_this_file(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    let read_index = || file_payload.file_state.borrow().entry_index;
    if file_payload.file_state.borrow().directory_listing.is_none() {
        return Err(create_uninitialized_error());
    }
    if read_index() > seek_position {
        native_context.call_method(&this_object, "rewind", Vec::new())?;
    }
    while read_index() < seek_position {
        let valid_value = native_context.call_method(&this_object, "valid", Vec::new())?;
        if !native_context.convert_to_bool(&valid_value) {
            return Err(NativeError::create_throw(
                "OutOfBoundsException",
                format!("Seek position {seek_position} is out of range"),
            ));
        }
        native_context.call_method(&this_object, "next", Vec::new())?;
    }
    Ok(PhpValue::Null)
}

/// `FilesystemIterator::rewind()`: the first entry, past the dots with
/// `SKIP_DOTS`.
fn run_filesystem_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    read_any_state(native_context, |file_state| {
        let does_skip_dots = file_state.iterator_flags & SKIP_DOTS_FLAG != 0;
        file_state.rewind_directory(does_skip_dots);
        Ok(PhpValue::Null)
    })
}

fn run_filesystem_key(native_context: &mut dyn NativeContext) -> NativeResult {
    read_any_state(native_context, read_tree_key)
}

fn run_filesystem_current(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_this_file(native_context)?;
    read_tree_value(native_context, &this_object)
}

/// The flags `getFlags()` and `setFlags()` read and write.
const SHOWN_FLAG_MASK: i64 = KEY_MODE_MASK | CURRENT_MODE_MASK | OTHER_MODE_MASK;

fn run_filesystem_get_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    read_any_state(native_context, |file_state| {
        Ok(PhpValue::Int(file_state.iterator_flags & SHOWN_FLAG_MASK))
    })
}

fn run_filesystem_set_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let new_flags = native_context.read_int_argument(0);
    read_any_state(native_context, |file_state| {
        file_state.iterator_flags =
            (file_state.iterator_flags & !SHOWN_FLAG_MASK) | (new_flags & SHOWN_FLAG_MASK);
        Ok(PhpValue::Null)
    })
}

/// `hasChildren(bool $allowLinks = false)`: whether the entry is a
/// directory other than `.` and `..`; a symbolic link counts only with
/// `$allowLinks` or `FOLLOW_SYMLINKS`.
fn run_recursive_has_children(native_context: &mut dyn NativeContext) -> NativeResult {
    let allows_links = native_context.read_bool_argument(0);
    let (file_name, iterator_flags) = {
        let (_, native_payload) = read_this_file(native_context)?;
        let mut file_state = downcast_file_payload(&native_payload)
            .file_state
            .borrow_mut();
        if file_state.entry_name.is_empty() || is_dot_name(&file_state.entry_name) {
            return Ok(PhpValue::Bool(false));
        }
        (file_state.read_file_name()?, file_state.iterator_flags)
    };
    if let Some(file_status) =
        nphp_ext_api::php_stream::stat_wrapper_path(native_context, &file_name, true)
    {
        return Ok(PhpValue::Bool(file_status.is_some_and(|file_metadata| {
            file_metadata.file_kind == FileKind::DirectoryNode
        })));
    }
    let file_access = native_context.get_file_access();
    let file_path = Path::new(OsStr::from_bytes(&file_name));
    let Ok(link_metadata) = file_access.read_file_metadata(file_path, false) else {
        return Ok(PhpValue::Bool(false));
    };
    if link_metadata.file_kind != FileKind::SymbolicLink {
        return Ok(PhpValue::Bool(
            link_metadata.file_kind == FileKind::DirectoryNode,
        ));
    }
    if !allows_links && iterator_flags & FOLLOW_SYMLINKS_FLAG == 0 {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(file_access.is_directory_path(file_path)))
}

/// `getChildren()`: a new iterator of the same class, built with its
/// constructor, over the entry's directory.
fn run_recursive_get_children(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_file(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    let (file_name, iterator_flags) = {
        let mut file_state = file_payload.file_state.borrow_mut();
        (file_state.read_file_name()?, file_state.iterator_flags)
    };
    let child_object = native_context.create_object(
        &this_object.get_class_name().convert_to_lossy_text(),
        vec![make_string_value(&file_name), PhpValue::Int(iterator_flags)],
    )?;
    if let Some(child_payload) = read_file_payload(&child_object) {
        let file_state = file_payload.file_state.borrow();
        let mut child_state = downcast_file_payload(&child_payload)
            .file_state
            .borrow_mut();
        let mut sub_path = match &file_state.sub_path {
            Some(parent_path) if !parent_path.is_empty() => {
                let mut sub_path = parent_path.clone();
                sub_path.push(b'/');
                sub_path
            }
            _ => Vec::new(),
        };
        sub_path.extend_from_slice(&file_state.entry_name);
        child_state.sub_path = Some(sub_path);
        child_state.info_class = file_state.info_class.clone();
        child_state.file_class = file_state.file_class.clone();
    }
    Ok(PhpValue::Object(child_object))
}

fn run_recursive_get_sub_path(native_context: &mut dyn NativeContext) -> NativeResult {
    read_any_state(native_context, |file_state| {
        Ok(make_string_value(
            &file_state.sub_path.clone().unwrap_or_default(),
        ))
    })
}

fn run_recursive_get_sub_pathname(native_context: &mut dyn NativeContext) -> NativeResult {
    read_any_state(native_context, |file_state| {
        let mut sub_pathname = match &file_state.sub_path {
            Some(sub_path) => {
                let mut sub_pathname = sub_path.clone();
                sub_pathname.push(b'/');
                sub_pathname
            }
            None => Vec::new(),
        };
        sub_pathname.extend_from_slice(&file_state.entry_name);
        Ok(make_string_value(&sub_pathname))
    })
}

/// `GlobIterator::count()`: how many paths matched.
fn run_glob_count(native_context: &mut dyn NativeContext) -> NativeResult {
    read_any_state(native_context, |file_state| {
        match &file_state.directory_listing {
            Some(directory_listing) if directory_listing.is_glob_listing() => {
                Ok(PhpValue::Int(directory_listing.count_entry_items() as i64))
            }
            _ => Err(NativeError::create_throw(
                "Error",
                "GlobIterator is not initialized",
            )),
        }
    })
}
