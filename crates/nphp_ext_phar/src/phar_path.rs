//! The path rules of php-src's phar extension: `phar_path_check()` (which
//! names may be inside an archive), `phar_fix_filepath()` (`.` and `..`
//! removed), `phar_detect_phar_fname_ext()` and `phar_split_fname()`
//! (where the archive ends in `phar:///path/app.phar/dir/file.php`).

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use nphp_ext_api::{FileKind, NativeContext};

use crate::phar_archive::read_phar_registry;

/// `phar_path_check()`'s result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PathCheckResult {
    /// A `?` ends the name there.
    QueryCut,
    PathValid,
    PathInvalid(&'static str),
}

/// php-src's `phar_path_check()` (its re2c scanner): whether a name may be
/// inside an archive. A leading slash is dropped from the returned name;
/// a `?` cuts the name before it.
pub(crate) fn check_entry_path(path_bytes: &[u8]) -> (PathCheckResult, Vec<u8>) {
    if path_bytes == b"." {
        return (
            PathCheckResult::PathInvalid("current directory reference"),
            path_bytes.to_vec(),
        );
    }
    if path_bytes == b".." {
        return (
            PathCheckResult::PathInvalid("upper directory reference"),
            path_bytes.to_vec(),
        );
    }
    let path_length = path_bytes.len();
    // The scanner reads a C string: past the end is NUL.
    let read_byte = |byte_index: usize| path_bytes.get(byte_index).copied().unwrap_or(0);
    let is_name_end = |byte_index: usize| matches!(read_byte(byte_index), b'/' | 0);
    let start_index = usize::from(path_bytes.first() == Some(&b'/'));
    let mut scan_index = 0;
    loop {
        let current_byte = read_byte(scan_index);
        if current_byte == b'/' && read_byte(scan_index + 1) == b'/' {
            return (
                PathCheckResult::PathInvalid("double slash"),
                path_bytes.to_vec(),
            );
        }
        if current_byte == b'/'
            && read_byte(scan_index + 1) == b'.'
            && read_byte(scan_index + 2) == b'.'
            && is_name_end(scan_index + 3)
        {
            return (
                PathCheckResult::PathInvalid("upper directory reference"),
                path_bytes.to_vec(),
            );
        }
        if current_byte == b'/' && read_byte(scan_index + 1) == b'.' && is_name_end(scan_index + 2)
        {
            return (
                PathCheckResult::PathInvalid("current directory reference"),
                path_bytes.to_vec(),
            );
        }
        match current_byte {
            b'\\' => {
                return (
                    PathCheckResult::PathInvalid("back-slash"),
                    path_bytes.to_vec(),
                );
            }
            b'*' => return (PathCheckResult::PathInvalid("star"), path_bytes.to_vec()),
            b'?' => {
                return (
                    PathCheckResult::QueryCut,
                    path_bytes[start_index..scan_index.max(start_index)].to_vec(),
                );
            }
            0 => {
                if scan_index != path_length {
                    return (
                        PathCheckResult::PathInvalid("illegal character"),
                        path_bytes.to_vec(),
                    );
                }
                return (
                    PathCheckResult::PathValid,
                    path_bytes[start_index..].to_vec(),
                );
            }
            _ => {}
        }
        match measure_utf8_sequence(&path_bytes[scan_index.min(path_length)..]) {
            Some(sequence_length) => scan_index += sequence_length,
            None => {
                return (
                    PathCheckResult::PathInvalid("illegal character"),
                    path_bytes.to_vec(),
                );
            }
        }
    }
}

/// The length of the UTF-8 sequence the scanner accepts at the start
/// (`UTF8_1` is `\x1A`-`\x7F`), `None` for anything else.
fn measure_utf8_sequence(sequence_bytes: &[u8]) -> Option<usize> {
    let lead_byte = *sequence_bytes.first()?;
    let is_tail = |byte_index: usize| {
        sequence_bytes
            .get(byte_index)
            .is_some_and(|tail_byte| (0x80..=0xBF).contains(tail_byte))
    };
    let in_range = |byte_index: usize, low_byte: u8, high_byte: u8| {
        sequence_bytes
            .get(byte_index)
            .is_some_and(|tail_byte| (low_byte..=high_byte).contains(tail_byte))
    };
    match lead_byte {
        0x1A..=0x7F => Some(1),
        0xC2..=0xDF if is_tail(1) => Some(2),
        0xE0 if in_range(1, 0xA0, 0xBF) && is_tail(2) => Some(3),
        0xE1..=0xEC | 0xEE..=0xEF if is_tail(1) && is_tail(2) => Some(3),
        0xED if in_range(1, 0x80, 0x9F) && is_tail(2) => Some(3),
        0xF0 if in_range(1, 0x90, 0xBF) && is_tail(2) && is_tail(3) => Some(4),
        0xF1..=0xF3 if is_tail(1) && is_tail(2) && is_tail(3) => Some(4),
        0xF4 if in_range(1, 0x80, 0x8F) && is_tail(2) && is_tail(3) => Some(4),
        _ => None,
    }
}

/// php-src's `phar_path_is_magic_phar_ex()`: `.phar` or something in it.
pub(crate) fn is_magic_phar_path(path_bytes: &[u8]) -> bool {
    let path_bytes = path_bytes.strip_prefix(b"/").unwrap_or(path_bytes);
    path_bytes.starts_with(b".phar")
        && (path_bytes.len() == 5 || matches!(path_bytes[5], b'/' | b'\\'))
}

/// php-src's `phar_validate_alias()`.
pub(crate) fn is_valid_alias(alias_bytes: &[u8]) -> bool {
    !alias_bytes
        .iter()
        .any(|alias_byte| matches!(alias_byte, b'/' | b'\\' | b':' | b';' | b'\n' | b'\r'))
}

/// php-src's `phar_fix_filepath()` without a current directory: the path
/// with a leading slash and `.`, `..` and repeated slashes removed.
pub(crate) fn fix_entry_path(path_bytes: &[u8]) -> Vec<u8> {
    let trimmed_path = path_bytes.strip_prefix(b"/").unwrap_or(path_bytes);
    let mut part_start = 0;
    while trimmed_path.get(part_start) == Some(&b'/') {
        part_start += 1;
    }
    if !trimmed_path[part_start..].contains(&b'/') {
        let last_part = &trimmed_path[part_start..];
        if last_part == b"." || last_part == b".." {
            return b"/".to_vec();
        }
        if !last_part.is_empty() {
            // php-src returns the path unchanged here.
            return path_bytes.to_vec();
        }
    }
    let mut fixed_path = b"/".to_vec();
    for path_part in trimmed_path.split(|path_byte| *path_byte == b'/') {
        if path_part.is_empty() || path_part == b"." {
            continue;
        }
        if path_part.len() >= 2 && path_part.iter().all(|path_byte| *path_byte == b'.') {
            while fixed_path.len() > 1 && fixed_path.last() != Some(&b'/') {
                fixed_path.pop();
            }
            if fixed_path.len() > 1 {
                fixed_path.pop();
            }
            continue;
        }
        if fixed_path.len() > 1 {
            fixed_path.push(b'/');
        }
        fixed_path.extend_from_slice(path_part);
    }
    fixed_path
}

/// What `phar_detect_phar_fname_ext()` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExtensionDetection {
    /// The archive's extension: where it starts and how long it is.
    FoundExtension(usize, usize),
    /// The first part is an alias in use (`phar://alias/file`): it ends
    /// where the slash is.
    AliasPrefix(usize),
    /// A URL (`http://`), which can't be an archive.
    UrlPath,
    /// No extension; where the last one tried started, if any.
    NotFound(Option<usize>),
}

/// php-src's `phar_detect_phar_fname_ext()`: where the archive's file
/// extension is in a path. `executable` is 1 for `.phar` archives, 0 for
/// data archives and 2 for either; `for_create` allows a file that
/// doesn't exist yet (2: only in an existing directory).
pub(crate) fn detect_archive_extension(
    native_context: &mut dyn NativeContext,
    file_name: &[u8],
    executable_kind: u8,
    for_create: u8,
    is_complete: bool,
) -> ExtensionDetection {
    if file_name.len() <= 1 {
        return ExtensionDetection::NotFound(None);
    }
    if let Some(slash_index) = file_name.iter().position(|name_byte| *name_byte == b'/')
        && slash_index > 0
    {
        if file_name[slash_index - 1] == b':'
            && slash_index < file_name.len() - 1
            && file_name[slash_index + 1] == b'/'
        {
            return ExtensionDetection::UrlPath;
        }
        if read_phar_registry(native_context)
            .find_alias(&file_name[..slash_index])
            .is_some()
        {
            return ExtensionDetection::AliasPrefix(slash_index);
        }
    }
    let known_items: Vec<(Vec<u8>, usize, bool)> = read_phar_registry(native_context)
        .collect_archive_items()
        .into_iter()
        .map(|shared_archive| {
            let archive_data = shared_archive.borrow();
            (
                archive_data.file_path.clone(),
                archive_data.extension_length,
                archive_data.is_data,
            )
        })
        .collect();
    let accept_known = |is_data: bool| match executable_kind {
        2 => true,
        1 => !is_data,
        _ => is_data,
    };
    for (known_path, extension_length, is_data) in &known_items {
        let is_match = if is_complete {
            known_path.as_slice() == file_name
        } else {
            known_path.len() <= file_name.len()
                && file_name.starts_with(known_path)
                && matches!(file_name.get(known_path.len()), None | Some(b'/') | Some(0))
        };
        if is_match {
            let extension_start = known_path.len() - extension_length;
            return if accept_known(*is_data) {
                ExtensionDetection::FoundExtension(extension_start, *extension_length)
            } else {
                ExtensionDetection::NotFound(Some(extension_start))
            };
        }
    }
    let find_dot = |search_start: usize| {
        file_name[search_start.min(file_name.len())..]
            .iter()
            .position(|name_byte| *name_byte == b'.')
            .map(|dot_index| dot_index + search_start)
    };
    let mut dot_position = find_dot(1);
    while let Some(mut dot_index) = dot_position {
        while dot_index > 0 && matches!(file_name[dot_index - 1], b'/' | 0) {
            match find_dot(dot_index + 1) {
                Some(next_index) => dot_index = next_index,
                None => return ExtensionDetection::NotFound(None),
            }
        }
        let slash_index = file_name[dot_index..]
            .iter()
            .position(|name_byte| *name_byte == b'/')
            .map(|slash_offset| slash_offset + dot_index);
        let Some(slash_index) = slash_index else {
            let extension_length = file_name.len() - dot_index;
            return if check_extension_text(
                native_context,
                file_name,
                dot_index,
                extension_length,
                executable_kind,
                for_create,
            ) {
                ExtensionDetection::FoundExtension(dot_index, extension_length)
            } else {
                ExtensionDetection::NotFound(Some(dot_index))
            };
        };
        let extension_length = slash_index - dot_index;
        if check_extension_text(
            native_context,
            file_name,
            dot_index,
            extension_length,
            executable_kind,
            for_create,
        ) {
            return ExtensionDetection::FoundExtension(dot_index, extension_length);
        }
        dot_position = find_dot(dot_index + 1);
        if dot_position.is_none() {
            return ExtensionDetection::NotFound(Some(dot_index));
        }
    }
    ExtensionDetection::NotFound(None)
}

/// php-src's `phar_check_str()`: whether the extension may name an
/// archive, and the file is one (`phar_analyze_path()`).
fn check_extension_text(
    native_context: &mut dyn NativeContext,
    file_name: &[u8],
    extension_start: usize,
    extension_length: usize,
    executable_kind: u8,
    for_create: u8,
) -> bool {
    if extension_length >= 50 {
        return false;
    }
    // php-src reads the C string from the extension on.
    let extension_text = &file_name[extension_start..];
    let phar_position = find_bytes(extension_text, b".phar");
    let is_phar_extension = |phar_index: usize| {
        (phar_index == 0 || extension_text[phar_index - 1] != b'/')
            && matches!(
                extension_text.get(phar_index + 5),
                None | Some(b'/') | Some(b'.')
            )
    };
    if executable_kind == 1 {
        let Some(phar_index) = phar_position else {
            return false;
        };
        if (phar_index != 0 && extension_text[phar_index - 1] == b'/')
            || extension_length < phar_index + 5
            || !matches!(
                extension_text.get(phar_index + 5),
                None | Some(b'/') | Some(b'.')
            )
        {
            return false;
        }
        return analyze_archive_path(
            native_context,
            &file_name[..extension_start + extension_length],
            for_create,
        );
    }
    let second_byte = extension_text.get(1).copied().unwrap_or(0);
    let is_named = !matches!(second_byte, b'.' | b'/' | 0);
    if executable_kind == 0 {
        if !phar_position.is_some_and(is_phar_extension) && is_named {
            return analyze_archive_path(
                native_context,
                &file_name[..extension_start + extension_length],
                for_create,
            );
        }
        return false;
    }
    is_named
        && analyze_archive_path(
            native_context,
            &file_name[..extension_start + extension_length],
            for_create,
        )
}

/// php-src's `phar_analyze_path()`: the archive is known, or is a file
/// (when it must exist), or, to create it, its directory exists.
fn analyze_archive_path(
    native_context: &mut dyn NativeContext,
    archive_path: &[u8],
    for_create: u8,
) -> bool {
    let file_access = native_context.get_file_access();
    if let Some(real_path) =
        nphp_ext_api::virtual_path::expand_file_path(&*file_access, archive_path)
        && read_phar_registry(native_context)
            .find_archive(&real_path)
            .is_some()
    {
        return true;
    }
    match stat_plain_path(native_context, archive_path) {
        Some(file_kind) => file_kind != FileKind::DirectoryNode && for_create != 1,
        None => {
            if for_create == 0 {
                return false;
            }
            let parent_path = match archive_path
                .iter()
                .rposition(|path_byte| *path_byte == b'/')
            {
                Some(slash_index) => &archive_path[..slash_index],
                None => {
                    // A name in the current directory.
                    return std::env::current_dir().is_ok();
                }
            };
            if parent_path.is_empty() {
                return true;
            }
            stat_plain_path(native_context, parent_path) == Some(FileKind::DirectoryNode)
        }
    }
}

/// The kind of a file on disk, `None` when it doesn't exist.
fn stat_plain_path(native_context: &mut dyn NativeContext, path_bytes: &[u8]) -> Option<FileKind> {
    native_context
        .get_file_access()
        .read_file_metadata(Path::new(OsStr::from_bytes(path_bytes)), true)
        .ok()
        .map(|file_metadata| file_metadata.file_kind)
}

/// The archive and the path inside it of a `phar://` URL.
pub(crate) struct SplitUrl {
    pub(crate) archive_name: Vec<u8>,
    /// With a leading slash, `.` and `..` removed (`/` for the root).
    pub(crate) entry_path: Vec<u8>,
}

/// php-src's `phar_split_fname()`: `Err` with the archive part to name in
/// an error ("no directory in ...") when there is one, else `Err(None)`.
pub(crate) fn split_archive_name(
    native_context: &mut dyn NativeContext,
    file_name: &[u8],
    executable_kind: u8,
    for_create: u8,
) -> Result<SplitUrl, Option<Vec<u8>>> {
    if file_name.contains(&0) {
        return Err(None);
    }
    let file_name = if file_name.len() >= 7 && file_name[..7].eq_ignore_ascii_case(b"phar://") {
        &file_name[7..]
    } else {
        file_name
    };
    let (extension_start, extension_length) = match detect_archive_extension(
        native_context,
        file_name,
        executable_kind,
        for_create,
        false,
    ) {
        ExtensionDetection::FoundExtension(extension_start, extension_length) => {
            (extension_start, extension_length)
        }
        ExtensionDetection::AliasPrefix(slash_index) => (slash_index, 0),
        ExtensionDetection::NotFound(None) | ExtensionDetection::UrlPath => {
            return Err(Some(file_name.to_vec()));
        }
        ExtensionDetection::NotFound(Some(_)) => return Err(None),
    };
    let archive_length = extension_start + extension_length;
    let archive_name = file_name[..archive_length].to_vec();
    let entry_path = if archive_length < file_name.len() {
        fix_entry_path(&file_name[archive_length..])
    } else {
        b"/".to_vec()
    };
    Ok(SplitUrl {
        archive_name,
        entry_path,
    })
}

pub(crate) fn find_bytes(haystack_bytes: &[u8], needle_bytes: &[u8]) -> Option<usize> {
    if needle_bytes.is_empty() || haystack_bytes.len() < needle_bytes.len() {
        return None;
    }
    haystack_bytes
        .windows(needle_bytes.len())
        .position(|window_bytes| window_bytes == needle_bytes)
}
