//! The real paths of the files a script includes, kept for two minutes
//! as PHP keeps them (`realpath_cache_ttl`): a loop that includes the same
//! files asks Linux for them once. A path that names no file isn't kept.

use crate::script_program::NameMap;
use crate::script_reader::follow_path;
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
}

impl PathStore {
    /// The real path of the file at `file_path`; `None` when there is
    /// none.
    pub(crate) fn find_real_path(&mut self, file_path: &str) -> Option<Rc<str>> {
        let current_second = read_current_second();
        if let Some((real_path, found_second)) = self.path_items.get(file_path)
            && current_second.wrapping_sub(*found_second) < KEPT_SECONDS
        {
            return Some(Rc::clone(real_path));
        }
        let real_path: Rc<str> = follow_path(file_path)?.into();
        if self.path_items.len() >= MAX_KEPT_PATHS {
            self.path_items.clear();
        }
        self.path_items
            .insert(file_path.into(), (Rc::clone(&real_path), current_second));
        Some(real_path)
    }
}

/// The seconds of a clock that only goes forward.
#[cfg(not(nphp_runtime))]
fn read_current_second() -> u64 {
    static START_TIME: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START_TIME
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs()
}

#[cfg(nphp_runtime)]
fn read_current_second() -> u64 {
    crate::source_files::read_current_second()
}
