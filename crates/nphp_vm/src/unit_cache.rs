//! The compiled-unit cache of a long-running server (`nphp -S`).
//!
//! A web server's worker runs one request after another in the same
//! process. Without a cache, every request compiles every file it
//! includes again (WordPress includes about 500). The cache keeps each
//! file's compiled unit between requests, as OPcache does, keyed by the
//! file's path and checked against its `stat()` on every use, as
//! OPcache's `opcache.validate_timestamps=1` with
//! `opcache.revalidate_freq=0` does: a file changed since it was compiled
//! (modification time, change time, size, device or inode) is compiled
//! again.
//!
//! A compiled unit is plain data (see dev-docs/07-compiler-and-vm.md):
//! no PHP values, no reference counts of a request, so sharing one between
//! requests carries nothing from one request into the next. What a
//! request builds from it (functions, classes, constants, static
//! variables) is the request's own and goes when the request ends.
//!
//! The cache is off until [`enable_unit_cache`] is called: the command
//! line runs each file once, so it gains nothing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use nphp_compiler::bytecode::CompiledScript;

/// What a cached unit was compiled from: the file's `stat()` at the time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub device_id: u64,
    pub inode_number: u64,
    pub byte_size: u64,
    pub modify_seconds: i64,
    pub modify_nanoseconds: i64,
    pub change_seconds: i64,
    pub change_nanoseconds: i64,
}

impl FileStamp {
    /// The stamp of the file at `file_path` now, or `None` when it can't
    /// be read (then nothing is cached for it).
    pub fn read_file_stamp(file_path: &Path) -> Option<FileStamp> {
        use std::os::unix::fs::MetadataExt;
        let file_metadata = std::fs::metadata(file_path).ok()?;
        if !file_metadata.is_file() {
            return None;
        }
        Some(FileStamp {
            device_id: file_metadata.dev(),
            inode_number: file_metadata.ino(),
            byte_size: file_metadata.size(),
            modify_seconds: file_metadata.mtime(),
            modify_nanoseconds: file_metadata.mtime_nsec(),
            change_seconds: file_metadata.ctime(),
            change_nanoseconds: file_metadata.ctime_nsec(),
        })
    }
}

/// Turns the cache on for the rest of the process.
pub fn enable_unit_cache() {
    IS_CACHE_ENABLED.store(true, Ordering::Relaxed);
}

/// Whether the cache is on.
pub fn is_unit_cache_enabled() -> bool {
    IS_CACHE_ENABLED.load(Ordering::Relaxed)
}

/// The file's compiled unit, if the cache is on and has one compiled from
/// the file as it is now; also the file's current stamp, to store a new
/// unit under.
pub fn find_cached_unit(file_path: &Path) -> (Option<Arc<CompiledScript>>, Option<FileStamp>) {
    if !is_unit_cache_enabled() {
        return (None, None);
    }
    let Some(file_stamp) = FileStamp::read_file_stamp(file_path) else {
        return (None, None);
    };
    let unit_map = UNIT_CACHE_MAP
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
    let cached_unit = unit_map
        .as_ref()
        .and_then(|unit_map| unit_map.get(file_path))
        .filter(|cached_entry| cached_entry.file_stamp == file_stamp)
        .map(|cached_entry| cached_entry.compiled_script.clone());
    (cached_unit, Some(file_stamp))
}

/// Keeps a unit compiled from the file with `file_stamp`. The stamp is
/// read again: a file changed while it was being read and compiled isn't
/// cached.
pub fn store_cached_unit(
    file_path: &Path,
    file_stamp: FileStamp,
    compiled_script: Arc<CompiledScript>,
) {
    if !is_unit_cache_enabled() || FileStamp::read_file_stamp(file_path) != Some(file_stamp) {
        return;
    }
    let mut unit_map = UNIT_CACHE_MAP
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
    unit_map.get_or_insert_with(HashMap::new).insert(
        file_path.to_path_buf(),
        CachedUnit {
            file_stamp,
            compiled_script,
        },
    );
}

/// The real path of an included file (`realpath()`), from the cache when
/// it was resolved in the last two minutes, as php-src's realpath cache
/// keeps it (`realpath_cache_ttl`, 120 seconds by default). Without the
/// unit cache, `resolve_path` runs every time.
pub fn find_real_path(
    file_path: &Path,
    resolve_path: impl FnOnce(&Path) -> Option<PathBuf>,
) -> Option<PathBuf> {
    if !is_unit_cache_enabled() {
        return resolve_path(file_path);
    }
    let now_time = std::time::Instant::now();
    {
        let real_path_map = REAL_PATH_CACHE_MAP
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
        if let Some((real_path, resolve_time)) = real_path_map
            .as_ref()
            .and_then(|real_path_map| real_path_map.get(file_path))
            && now_time.duration_since(*resolve_time) < REAL_PATH_LIFETIME
        {
            return Some(real_path.clone());
        }
    }
    let real_path = resolve_path(file_path)?;
    REAL_PATH_CACHE_MAP
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(file_path.to_path_buf(), (real_path.clone(), now_time));
    Some(real_path)
}

/// php-src's default `realpath_cache_ttl`.
const REAL_PATH_LIFETIME: std::time::Duration = std::time::Duration::from_secs(120);

static IS_CACHE_ENABLED: AtomicBool = AtomicBool::new(false);

static UNIT_CACHE_MAP: Mutex<Option<HashMap<PathBuf, CachedUnit>>> = Mutex::new(None);

type RealPathMap = HashMap<PathBuf, (PathBuf, std::time::Instant)>;

static REAL_PATH_CACHE_MAP: Mutex<Option<RealPathMap>> = Mutex::new(None);

struct CachedUnit {
    file_stamp: FileStamp,
    compiled_script: Arc<CompiledScript>,
}
