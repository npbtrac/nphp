//! The files of a folder that `nphp compile` reads, in a fixed order.

use std::path::{Path, PathBuf};

/// A file found below the compiled folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedFile {
    /// Its path relative to the folder, `/`-separated.
    pub relative_path: Vec<u8>,
    /// Its path on disk.
    pub file_path: PathBuf,
}

impl ScannedFile {
    /// Whether it is a PHP file (`.php`), which is compiled.
    pub fn is_php_file(&self) -> bool {
        self.relative_path.ends_with(b".php")
    }
}

/// Every file below `folder_path`, sorted by relative path. A symbolic
/// link to a file counts as the file; one to a folder is not followed, so
/// a loop of links can't make the scan endless.
pub fn scan_folder_files(folder_path: &Path) -> std::io::Result<Vec<ScannedFile>> {
    let mut scanned_file_items = Vec::new();
    collect_folder_files(folder_path, &mut Vec::new(), &mut scanned_file_items)?;
    scanned_file_items
        .sort_by(|left_file, right_file| left_file.relative_path.cmp(&right_file.relative_path));
    Ok(scanned_file_items)
}

fn collect_folder_files(
    folder_path: &Path,
    relative_prefix: &mut Vec<u8>,
    scanned_file_items: &mut Vec<ScannedFile>,
) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    for dir_entry in std::fs::read_dir(folder_path)? {
        let dir_entry = dir_entry?;
        let entry_path = dir_entry.path();
        let mut file_type = dir_entry.file_type()?;
        if file_type.is_symlink() {
            match std::fs::metadata(&entry_path) {
                Ok(target_metadata) if target_metadata.is_file() => {
                    file_type = target_metadata.file_type()
                }
                // A link to a folder, or a broken link: skipped.
                _ => continue,
            }
        }
        let prefix_length = relative_prefix.len();
        if prefix_length > 0 {
            relative_prefix.push(b'/');
        }
        relative_prefix.extend_from_slice(dir_entry.file_name().as_bytes());
        if file_type.is_dir() {
            collect_folder_files(&entry_path, relative_prefix, scanned_file_items)?;
        } else if file_type.is_file() {
            scanned_file_items.push(ScannedFile {
                relative_path: relative_prefix.clone(),
                file_path: entry_path,
            });
        }
        relative_prefix.truncate(prefix_length);
    }
    Ok(())
}
