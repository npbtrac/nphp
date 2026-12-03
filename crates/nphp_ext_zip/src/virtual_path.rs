//! The path handling php-src's zip extension gets from Zend's virtual
//! current directory (`zend_virtual_cwd.c`): `virtual_file_ex()` in its
//! `CWD_EXPAND` mode, which removes `.`, `..` and repeated slashes
//! without looking at the file system (how `extractTo()` cleans an entry
//! name), and `expand_filepath()`, which makes a path absolute against the
//! current directory (how `open()` names the archive).

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use nphp_ext_api::FileAccess;

/// `MAXPATHLEN` on Linux.
pub(crate) const MAX_PATH_LENGTH: usize = 4096;

/// `virtual_file_ex()` with an empty current directory and `CWD_EXPAND`:
/// the cleaned path, or `None` where php-src fails (an empty path, one of
/// `MAXPATHLEN - 1` bytes or more).
pub(crate) fn expand_virtual_path(path_bytes: &[u8]) -> Option<Vec<u8>> {
    let path_length = path_bytes.len();
    if path_length == 0 || path_length >= MAX_PATH_LENGTH - 1 {
        return None;
    }
    // php-src works in a `char[MAXPATHLEN]`; the code below reads a few
    // bytes past the path's end, so the buffer keeps that size.
    let mut path_buffer = vec![0u8; MAX_PATH_LENGTH + 8];
    path_buffer[..path_length].copy_from_slice(path_bytes);
    let start_index = usize::from(path_bytes[0] == b'/');
    let has_trailing_slash = path_bytes[path_length - 1] == b'/';
    let mut resolved_length = expand_path_part(&mut path_buffer, start_index, path_length)?;
    if start_index == 0 && resolved_length == 0 {
        path_buffer[0] = b'.';
        resolved_length = 1;
    }
    if has_trailing_slash && resolved_length > 0 && path_buffer[resolved_length - 1] != b'/' {
        if resolved_length >= MAX_PATH_LENGTH - 1 {
            return None;
        }
        path_buffer[resolved_length] = b'/';
        resolved_length += 1;
    }
    path_buffer.truncate(resolved_length);
    Some(path_buffer)
}

/// php-src's `expand_filepath()` (`CWD_FILEPATH`): the path made absolute
/// against the current directory, `.` and `..` removed, and symbolic
/// links resolved where the path exists. `None` where php-src fails (an
/// empty path, one too long).
pub(crate) fn expand_file_path(file_access: &dyn FileAccess, path_bytes: &[u8]) -> Option<Vec<u8>> {
    if path_bytes.is_empty() {
        return None;
    }
    let mut full_bytes = Vec::new();
    if path_bytes[0] != b'/' {
        let current_path = std::env::current_dir().ok()?;
        full_bytes.extend_from_slice(current_path.as_os_str().as_bytes());
        if full_bytes.last() != Some(&b'/') {
            full_bytes.push(b'/');
        }
        if full_bytes.len() + path_bytes.len() >= MAX_PATH_LENGTH - 1 {
            return None;
        }
    }
    full_bytes.extend_from_slice(path_bytes);
    let expanded_bytes = expand_virtual_path(&full_bytes)?;
    let expanded_path = Path::new(OsStr::from_bytes(&expanded_bytes));
    if let Ok(real_path) = file_access.canonicalize_path(expanded_path) {
        return Some(real_path.as_os_str().as_bytes().to_vec());
    }
    // A path that doesn't exist yet: its folder's links are resolved.
    if let (Some(parent_path), Some(file_name)) =
        (expanded_path.parent(), expanded_path.file_name())
        && let Ok(real_parent) = file_access.canonicalize_path(parent_path)
    {
        let mut joined_path = real_parent;
        joined_path.push(file_name);
        let mut joined_bytes = joined_path.as_os_str().as_bytes().to_vec();
        if expanded_bytes.last() == Some(&b'/') && joined_bytes.last() != Some(&b'/') {
            joined_bytes.push(b'/');
        }
        return Some(joined_bytes);
    }
    Some(expanded_bytes)
}

/// php-src's `tsrm_realpath_r()` in `CWD_EXPAND` mode, on
/// `path_buffer[..part_length]`: the new length, `None` for its -1.
fn expand_path_part(
    path_buffer: &mut [u8],
    start_index: usize,
    mut part_length: usize,
) -> Option<usize> {
    loop {
        if part_length <= start_index {
            return Some(start_index);
        }
        let mut slash_index = part_length;
        while slash_index > start_index && path_buffer[slash_index - 1] != b'/' {
            slash_index -= 1;
        }
        if slash_index == part_length
            || (slash_index + 1 == part_length && path_buffer[slash_index] == b'.')
        {
            // Repeated slashes and `.`.
            part_length = slash_index.saturating_sub(1);
            continue;
        }
        if slash_index + 2 == part_length
            && path_buffer[slash_index] == b'.'
            && path_buffer[slash_index + 1] == b'.'
        {
            // `..` and the folder before it.
            if slash_index <= start_index + 1 {
                return Some(if start_index > 0 {
                    start_index
                } else {
                    part_length
                });
            }
            let parent_length = expand_path_part(path_buffer, start_index, slash_index - 1);
            let mut result_length = parent_length.unwrap_or(usize::MAX);
            if let Some(parent_length) = parent_length
                && parent_length > start_index
            {
                result_length = parent_length - 1;
                while result_length > start_index && path_buffer[result_length] != b'/' {
                    result_length -= 1;
                }
                if start_index == 0 {
                    // A leading `..` of a relative path stays.
                    if result_length == 0
                        && path_buffer[0] == b'.'
                        && path_buffer[1] == b'.'
                        && path_buffer[2] == b'/'
                    {
                        path_buffer[3] = b'.';
                        path_buffer[4] = b'.';
                        path_buffer[5] = b'/';
                        result_length = 5;
                    } else if result_length > 0
                        && path_buffer[result_length + 1] == b'.'
                        && path_buffer[result_length + 2] == b'.'
                        && path_buffer[result_length + 3] == b'/'
                    {
                        result_length += 4;
                        path_buffer[result_length] = b'.';
                        path_buffer[result_length + 1] = b'.';
                        path_buffer[result_length + 2] = b'/';
                        result_length += 2;
                    }
                }
            } else if start_index == 0 && parent_length == Some(0) {
                path_buffer[0] = b'.';
                path_buffer[1] = b'.';
                path_buffer[2] = b'/';
                result_length = 2;
            }
            return (result_length != usize::MAX).then_some(result_length);
        }
        path_buffer[part_length] = 0;
        let saved_part = path_buffer[..=part_length].to_vec();
        let mut result_length = if slash_index <= start_index + 1 {
            start_index
        } else {
            let parent_length = expand_path_part(path_buffer, start_index, slash_index - 1)?;
            if parent_length > start_index {
                path_buffer[parent_length] = b'/';
                parent_length + 1
            } else {
                parent_length
            }
        };
        if result_length + part_length >= MAX_PATH_LENGTH - 1 + slash_index {
            return None;
        }
        let copied_length = part_length - slash_index;
        path_buffer[result_length..=result_length + copied_length]
            .copy_from_slice(&saved_part[slash_index..=part_length]);
        result_length += copied_length;
        return Some(result_length);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expand_text(path_text: &str) -> Option<String> {
        expand_virtual_path(path_text.as_bytes())
            .map(|expanded_bytes| String::from_utf8(expanded_bytes).expect("ASCII"))
    }

    #[test]
    fn expands_like_php() {
        assert_eq!(expand_text("a/b/c.txt").as_deref(), Some("a/b/c.txt"));
        assert_eq!(expand_text("a//b/./c.txt").as_deref(), Some("a/b/c.txt"));
        assert_eq!(expand_text("a/../b.txt").as_deref(), Some("b.txt"));
        assert_eq!(
            expand_text("../../evil.txt").as_deref(),
            Some("../../evil.txt")
        );
        assert_eq!(expand_text("a/../../b.txt").as_deref(), Some("../b.txt"));
        assert_eq!(expand_text("/a/../../etc/x").as_deref(), Some("/etc/x"));
        assert_eq!(expand_text("dir/").as_deref(), Some("dir/"));
        assert_eq!(expand_text(".").as_deref(), Some("."));
        assert_eq!(expand_text("./").as_deref(), Some("./"));
        assert_eq!(expand_text("").as_deref(), None);
    }
}
