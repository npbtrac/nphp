//! The real paths of the files a script includes, kept for two minutes
//! as PHP keeps them (`realpath_cache_ttl`): a loop that includes the same
//! files asks Linux for them once. A path that names no file isn't kept.

use crate::script_program::NameMap;
use crate::script_reader::follow_path;
use crate::source_files::{ClockLook, OpenedFile, read_current_second};
use alloc::rc::Rc;
use alloc::string::String;

/// How long a path is kept, in seconds: PHP's `realpath_cache_ttl`.
const KEPT_SECONDS: u64 = 120;
/// How many paths are kept; one more, and all are looked for again.
const MAX_KEPT_PATHS: usize = 4096;

/// The real paths of the folders of included files, kept as long: the
/// files of one folder need only one look at the folders above them.
#[derive(Default)]
pub(crate) struct FolderStore {
    folder_items: NameMap<String, (Rc<str>, u64)>,
}

impl FolderStore {
    /// Opens the file at `file_path` by its real path, which this gives;
    /// `None` when that takes another way: it is a link, or it can't be
    /// opened.
    pub(crate) fn open_file(
        &mut self,
        file_path: &str,
        current_second: u64,
    ) -> Option<(String, OpenedFile)> {
        let (folder_path, file_name) = match file_path.rfind('/') {
            Some(0) => ("/", &file_path[1..]),
            Some(slash_offset) => (&file_path[..slash_offset], &file_path[slash_offset + 1..]),
            None => (".", file_path),
        };
        if matches!(file_name, "" | "." | "..") {
            return None;
        }
        let found_folder = self
            .folder_items
            .get(folder_path)
            .filter(|(_, found_second)| current_second.wrapping_sub(*found_second) < KEPT_SECONDS)
            .map(|(real_folder, _)| Rc::clone(real_folder));
        let real_folder = match found_folder {
            Some(real_folder) => real_folder,
            None => {
                let real_folder: Rc<str> = follow_path(folder_path)?.into();
                if self.folder_items.len() >= MAX_KEPT_PATHS {
                    self.folder_items.clear();
                }
                self.folder_items.insert(
                    folder_path.into(),
                    (Rc::clone(&real_folder), current_second),
                );
                real_folder
            }
        };
        let mut real_path = String::with_capacity(real_folder.len() + 1 + file_name.len());
        real_path.push_str(&real_folder);
        if !real_folder.ends_with('/') {
            real_path.push('/');
        }
        real_path.push_str(file_name);
        let opened_file = OpenedFile::open_unlinked(&real_path)?;
        Some((real_path, opened_file))
    }
}

#[derive(Default)]
pub(crate) struct PathStore {
    /// Each path with its real path, and when it was looked for.
    path_items: NameMap<String, (Rc<str>, u64)>,
    folder_store: FolderStore,
    last_look: Option<ClockLook>,
}

impl PathStore {
    /// The real path of the file at `file_path`, `None` when there is
    /// none; and the file, when it was opened to find it.
    pub(crate) fn find_real_path(
        &mut self,
        file_path: &str,
    ) -> (Option<Rc<str>>, Option<OpenedFile>) {
        let current_second = read_current_second(&mut self.last_look);
        if let Some((real_path, found_second)) = self.path_items.get(file_path)
            && current_second.wrapping_sub(*found_second) < KEPT_SECONDS
        {
            return (Some(Rc::clone(real_path)), None);
        }
        if let Some((real_path, opened_file)) =
            self.folder_store.open_file(file_path, current_second)
        {
            let real_path: Rc<str> = real_path.into();
            self.keep_path(file_path, Rc::clone(&real_path), current_second);
            return (Some(real_path), Some(opened_file));
        }
        let opened_file = OpenedFile::open_file(file_path).ok();
        let opened_path = opened_file.as_ref().and_then(OpenedFile::find_path);
        // A file that can't be read has a path too.
        let Some(real_path) = opened_path.or_else(|| follow_path(file_path)) else {
            return (None, opened_file);
        };
        let real_path: Rc<str> = real_path.into();
        self.keep_path(file_path, Rc::clone(&real_path), current_second);
        (Some(real_path), opened_file)
    }

    /// Keeps the real path of a file that was included without this
    /// store, so that it is named as PHP names it once it is gone.
    #[cfg(not(nphp_runtime))]
    pub(crate) fn note_real_path(&mut self, file_path: &str, real_path: &str) {
        let current_second = read_current_second(&mut self.last_look);
        if !self.path_items.contains_key(file_path) {
            self.keep_path(file_path, real_path.into(), current_second);
        }
    }

    fn keep_path(&mut self, file_path: &str, real_path: Rc<str>, found_second: u64) {
        if self.path_items.len() >= MAX_KEPT_PATHS {
            self.path_items.clear();
        }
        self.path_items
            .insert(file_path.into(), (real_path, found_second));
    }
}

#[cfg(test)]
mod path_store_tests {
    use super::PathStore;

    /// A path that names no file is looked for again; one that does keeps
    /// the file it named, as PHP's does.
    #[test]
    fn keeps_only_found_paths() {
        let test_folder =
            std::env::temp_dir().join(format!("nphp-path-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&test_folder);
        std::fs::create_dir_all(&test_folder).expect("test folder");
        let link_path = test_folder.join("link.php");
        let link_text = link_path.to_str().expect("a path in UTF-8");
        let mut path_store = PathStore::default();
        assert_eq!(path_store.find_real_path(link_text).0, None);
        for file_name in ["first.php", "second.php"] {
            std::fs::write(test_folder.join(file_name), "").expect("test file");
            let _ = std::fs::remove_file(&link_path);
            std::os::unix::fs::symlink(file_name, &link_path).expect("a link");
            let real_path = path_store.find_real_path(link_text).0.expect("a file");
            assert!(real_path.ends_with("/first.php"), "{real_path}");
        }
        let _ = std::fs::remove_dir_all(&test_folder);
    }

    /// A file is opened by its folder's real path, which is looked for
    /// once: links to the folder and to the file, `..` and a path with no
    /// folder give what Linux would.
    #[test]
    fn opens_files_by_their_folders() {
        let test_folder =
            std::env::temp_dir().join(format!("nphp-folder-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&test_folder);
        for folder_name in ["first/inner", "second"] {
            std::fs::create_dir_all(test_folder.join(folder_name)).expect("test folder");
        }
        for (file_path, file_text) in [
            ("first/page.php", "first page"),
            ("first/inner/item.php", "item"),
            ("second/page.php", "second page"),
            ("second/other.php", "other"),
        ] {
            std::fs::write(test_folder.join(file_path), file_text).expect("test file");
        }
        for (target_path, link_path) in [
            ("first", "folder"),
            ("page.php", "first/link.php"),
            ("nothing.php", "first/broken.php"),
        ] {
            std::os::unix::fs::symlink(target_path, test_folder.join(link_path)).expect("a link");
        }
        let test_folder = test_folder.canonicalize().expect("the folder");
        let mut path_store = PathStore::default();
        let mut find_file = |file_path: &str| {
            let full_path = format!("{}/{file_path}", test_folder.display());
            let (real_path, opened_file) = path_store.find_real_path(&full_path);
            let real_path = real_path.map(|real_path| {
                let folder_text = test_folder.to_string_lossy().into_owned();
                real_path.replace(&folder_text, "ROOT")
            });
            let file_bytes = opened_file.and_then(|opened_file| opened_file.read_bytes().ok());
            let file_text =
                file_bytes.map(|file_bytes| String::from_utf8_lossy(&file_bytes).into());
            (real_path.unwrap_or_default(), file_text.unwrap_or_default())
        };
        for (file_path, real_path, file_text) in [
            ("folder/page.php", "ROOT/first/page.php", "first page"),
            ("folder/link.php", "ROOT/first/page.php", "first page"),
            ("folder//page.php", "ROOT/first/page.php", "first page"),
            ("folder/inner/item.php", "ROOT/first/inner/item.php", "item"),
            (
                "folder/inner/../page.php",
                "ROOT/first/page.php",
                "first page",
            ),
            ("second/./page.php", "ROOT/second/page.php", "second page"),
            ("folder/broken.php", "", ""),
            ("folder/missing.php", "", ""),
            ("missing/page.php", "", ""),
            ("second/page.php/", "", ""),
        ] {
            let found_file: (String, String) = find_file(file_path);
            assert_eq!(
                (found_file.0.as_str(), found_file.1.as_str()),
                (real_path, file_text),
                "{file_path}"
            );
        }
        // The folder's link changes: as in PHP, its files stay those of the
        // folder it named, for two minutes.
        std::fs::remove_file(test_folder.join("folder")).expect("the link");
        std::os::unix::fs::symlink("second", test_folder.join("folder")).expect("a link");
        std::fs::write(test_folder.join("first/new.php"), "new").expect("test file");
        assert_eq!(
            find_file("folder/new.php"),
            (String::from("ROOT/first/new.php"), String::from("new"))
        );
        let _ = std::fs::remove_dir_all(&test_folder);
    }
}
