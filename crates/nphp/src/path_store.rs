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

#[derive(Default)]
pub(crate) struct PathStore {
    /// Each path with its real path, and when it was looked for.
    path_items: NameMap<String, (Rc<str>, u64)>,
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
}
