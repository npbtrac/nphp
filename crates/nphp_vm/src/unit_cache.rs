//! The compiled-unit cache of a long-running server (`nphp fpm`,
//! `nphp -S`): nphp's OPcache.
//!
//! A web server runs one request after another. Without a cache, every
//! request compiles every file it includes again (WordPress includes
//! about 500). The cache keeps each file's compiled unit between requests,
//! keyed by the file's path, and shares it between every worker thread of
//! the process: a compiled unit is plain, immutable data (see
//! dev-docs/07-compiler-and-vm.md), held in an `Arc`, with no PHP values
//! or reference counts of a request, so sharing one carries nothing from
//! one request into another. What a request builds from it (functions,
//! classes, constants, static variables) is the request's own and goes
//! when the request ends.
//!
//! It follows OPcache's settings ([`UnitCacheSetting`]):
//!
//! - `opcache.validate_timestamps` (on): a cached unit is checked against
//!   the file's `stat()` (modification time, change time, size, device and
//!   inode), and compiled again when the file changed;
//! - `opcache.revalidate_freq` (2 seconds): that check is made at most
//!   once in that many seconds per file (0: on every use);
//! - `opcache.file_update_protection` (2 seconds): a file changed less
//!   than that long ago isn't cached (it may still be being written);
//! - `opcache.memory_consumption` (128 MB) and
//!   `opcache.max_accelerated_files` (10000) bound the cache. A unit that
//!   doesn't fit isn't cached and the cache is "full"; once units that were
//!   dropped (`wasted` memory) are more than `opcache.max_wasted_percentage`
//!   (5%) of it, the cache starts over, as OPcache restarts.
//!
//! A unit's size is what its compiling allocated and kept (measured with
//! the allocation counter of the thread that compiled it).
//!
//! `opcache_invalidate()`, `opcache_reset()`, `opcache_is_script_cached()`
//! and `opcache_get_status()` work on this cache, through
//! `nphp_ext_api::code_cache`. The cache is off until [`enable_unit_cache_with`]
//! is called: the command line runs each file once, and PHP's OPcache is
//! off there (`opcache.enable_cli=0`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use nphp_compiler::bytecode::CompiledScript;
use nphp_ext_api::code_cache::{CachedScriptStatus, CodeCacheControl, CodeCacheStatus};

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

/// OPcache's settings for the cache (`opcache.*`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitCacheSetting {
    pub is_validating_timestamps: bool,
    pub revalidate_seconds: u64,
    pub update_protection_seconds: u64,
    pub memory_limit_size: usize,
    pub max_unit_count: usize,
    pub max_wasted_ratio: f64,
}

impl Default for UnitCacheSetting {
    fn default() -> Self {
        Self {
            is_validating_timestamps: true,
            revalidate_seconds: 2,
            update_protection_seconds: 2,
            memory_limit_size: 128 * 1024 * 1024,
            max_unit_count: 10000,
            max_wasted_ratio: 0.05,
        }
    }
}

impl UnitCacheSetting {
    /// The settings from php.ini and `-d` (`name`, `value` in order; the
    /// last one wins), as OPcache reads them at startup.
    pub fn read_configured_setting(configured_items: &[(String, String)]) -> UnitCacheSetting {
        let read_value = |setting_name: &str| {
            configured_items
                .iter()
                .rev()
                .find(|(configured_name, _)| configured_name == setting_name)
                .map(|(_, configured_value)| configured_value.trim().to_string())
        };
        let read_number = |setting_name: &str| {
            read_value(setting_name).map(|value_text| {
                let digit_end = value_text
                    .find(|value_char: char| !value_char.is_ascii_digit())
                    .unwrap_or(value_text.len());
                value_text[..digit_end].parse::<u64>().unwrap_or(0)
            })
        };
        let mut unit_setting = UnitCacheSetting::default();
        if let Some(value_text) = read_value("opcache.validate_timestamps") {
            unit_setting.is_validating_timestamps = is_ini_text_on(&value_text);
        }
        if let Some(revalidate_seconds) = read_number("opcache.revalidate_freq") {
            unit_setting.revalidate_seconds = revalidate_seconds;
        }
        if let Some(protection_seconds) = read_number("opcache.file_update_protection") {
            unit_setting.update_protection_seconds = protection_seconds;
        }
        // In megabytes; OPcache takes at least 8.
        if let Some(memory_megabytes) = read_number("opcache.memory_consumption") {
            unit_setting.memory_limit_size = (memory_megabytes.max(8) as usize) * 1024 * 1024;
        }
        if let Some(max_unit_count) = read_number("opcache.max_accelerated_files") {
            unit_setting.max_unit_count = (max_unit_count as usize).clamp(200, 1_000_000);
        }
        if let Some(wasted_percentage) = read_value("opcache.max_wasted_percentage")
            .and_then(|value_text| value_text.parse::<f64>().ok())
        {
            unit_setting.max_wasted_ratio = (wasted_percentage / 100.0).clamp(0.01, 0.5);
        }
        unit_setting
    }
}

/// Whether OPcache is on for a server with these settings
/// (`opcache.enable`, on by default).
pub fn is_cache_configured_on(configured_items: &[(String, String)]) -> bool {
    configured_items
        .iter()
        .rev()
        .find(|(configured_name, _)| configured_name == "opcache.enable")
        .is_none_or(|(_, configured_value)| is_ini_text_on(configured_value.trim()))
}

fn is_ini_text_on(value_text: &str) -> bool {
    matches!(
        value_text.to_ascii_lowercase().as_str(),
        "1" | "on" | "yes" | "true"
    ) || value_text
        .parse::<i64>()
        .is_ok_and(|value_number| value_number != 0)
}

/// Turns the cache on for the rest of the process, with OPcache's
/// settings, and lets the OPcache functions use it.
pub fn enable_unit_cache_with(unit_setting: UnitCacheSetting) {
    {
        let mut cache_state = lock_cache_state();
        cache_state.unit_setting = unit_setting;
        if cache_state.start_time == 0 {
            cache_state.start_time = read_unix_seconds();
        }
    }
    IS_CACHE_ENABLED.store(true, Ordering::Relaxed);
    nphp_ext_api::code_cache::register_code_cache(&UNIT_CACHE_CONTROL);
}

/// Whether the cache is on.
pub fn is_unit_cache_enabled() -> bool {
    IS_CACHE_ENABLED.load(Ordering::Relaxed)
}

/// The file's compiled unit, if the cache is on and has one compiled from
/// the file as it is now (checked as the settings say); also the file's
/// current stamp, to store a new unit under, when it was read.
pub fn find_cached_unit(file_path: &Path) -> (Option<Arc<CompiledScript>>, Option<FileStamp>) {
    if !is_unit_cache_enabled() {
        return (None, None);
    }
    let now_time = Instant::now();
    let cached_stamp = {
        let mut cache_state = lock_cache_state();
        let unit_setting = cache_state.unit_setting;
        match cache_state.unit_map.get_mut(file_path) {
            Some(cached_entry) => {
                let is_fresh = !unit_setting.is_validating_timestamps
                    || (unit_setting.revalidate_seconds > 0
                        && now_time.duration_since(cached_entry.validate_time)
                            < Duration::from_secs(unit_setting.revalidate_seconds));
                if is_fresh {
                    let compiled_script = cached_entry.compiled_script.clone();
                    cached_entry.note_hit();
                    HIT_COUNT.fetch_add(1, Ordering::Relaxed);
                    return (Some(compiled_script), None);
                }
                Some(cached_entry.file_stamp)
            }
            None => None,
        }
    };
    let file_stamp = FileStamp::read_file_stamp(file_path);
    let mut cache_state = lock_cache_state();
    if let Some(cached_stamp) = cached_stamp {
        if file_stamp == Some(cached_stamp)
            && let Some(cached_entry) = cache_state.unit_map.get_mut(file_path)
            && cached_entry.file_stamp == cached_stamp
        {
            cached_entry.validate_time = now_time;
            cached_entry.note_hit();
            HIT_COUNT.fetch_add(1, Ordering::Relaxed);
            return (Some(cached_entry.compiled_script.clone()), file_stamp);
        }
        // The file changed: its unit is dropped (wasted until a restart).
        cache_state.discard_unit(file_path);
    }
    MISS_COUNT.fetch_add(1, Ordering::Relaxed);
    (None, file_stamp)
}

/// Keeps a unit compiled from the file with `file_stamp`; `unit_size` is
/// what compiling it kept allocated. The stamp is read again: a file
/// changed while it was being read and compiled isn't cached, nor one
/// changed less than `opcache.file_update_protection` seconds ago.
pub fn store_cached_unit(
    file_path: &Path,
    file_stamp: FileStamp,
    compiled_script: Arc<CompiledScript>,
    unit_size: usize,
) {
    if !is_unit_cache_enabled() || FileStamp::read_file_stamp(file_path) != Some(file_stamp) {
        return;
    }
    let mut cache_state = lock_cache_state();
    let protection_seconds = cache_state.unit_setting.update_protection_seconds as i64;
    if protection_seconds > 0
        && file_stamp.modify_seconds > read_unix_seconds() - protection_seconds
    {
        return;
    }
    cache_state.discard_unit(file_path);
    // In OPcache's terms (see [`UNIT_FOOTPRINT_RATIO`]); a unit always
    // takes something, even when the counter can't tell.
    let unit_size = (unit_size / UNIT_FOOTPRINT_RATIO).max(1024);
    let unit_setting = cache_state.unit_setting;
    let is_over_memory = cache_state.used_memory_size + cache_state.wasted_memory_size + unit_size
        > unit_setting.memory_limit_size;
    let is_over_count = cache_state.unit_map.len() >= unit_setting.max_unit_count;
    if is_over_memory || is_over_count {
        cache_state.is_cache_full = true;
        let wasted_ratio =
            cache_state.wasted_memory_size as f64 / unit_setting.memory_limit_size as f64;
        if wasted_ratio > unit_setting.max_wasted_ratio || is_over_count {
            // OPcache's restart: everything is dropped and compiled again.
            cache_state.restart_cache();
            if is_over_count {
                cache_state.hash_restart_count += 1;
            } else {
                cache_state.oom_restart_count += 1;
            }
        } else {
            return;
        }
    }
    cache_state.used_memory_size += unit_size;
    let now_seconds = read_unix_seconds();
    cache_state.unit_map.insert(
        file_path.to_path_buf(),
        CachedUnit {
            file_stamp,
            compiled_script,
            unit_size,
            validate_time: Instant::now(),
            hit_count: 0,
            last_used_time: now_seconds,
        },
    );
}

/// Runs `compile_action` and measures what it left allocated on this
/// thread: the size of the unit it made, for the cache.
pub fn measure_unit_size<T>(compile_action: impl FnOnce() -> T) -> (T, usize) {
    let size_before = nphp_runtime::allocation_counter::read_allocated_size().unwrap_or(0);
    let action_result = compile_action();
    let size_after = nphp_runtime::allocation_counter::read_allocated_size().unwrap_or(0);
    (action_result, size_after.saturating_sub(size_before))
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
    let now_time = Instant::now();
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

/// How many of nphp's bytes a compiled unit takes for each byte of
/// OPcache's shared memory: nphp's bytecode is laid out for speed, not
/// size (WordPress's 508 files take about 72 MB in nphp, 9 MB in OPcache).
/// Sizes are counted and reported in OPcache's terms, so
/// `opcache.memory_consumption` holds as many files as in PHP.
const UNIT_FOOTPRINT_RATIO: usize = 8;

/// php-src's default `realpath_cache_ttl`.
const REAL_PATH_LIFETIME: Duration = Duration::from_secs(120);

static IS_CACHE_ENABLED: AtomicBool = AtomicBool::new(false);

static HIT_COUNT: AtomicU64 = AtomicU64::new(0);

static MISS_COUNT: AtomicU64 = AtomicU64::new(0);

static CACHE_STATE: Mutex<Option<CacheState>> = Mutex::new(None);

type RealPathMap = HashMap<PathBuf, (PathBuf, Instant)>;

static REAL_PATH_CACHE_MAP: Mutex<Option<RealPathMap>> = Mutex::new(None);

static UNIT_CACHE_CONTROL: UnitCacheControl = UnitCacheControl;

/// The cache, behind its lock (made on first use).
struct CacheGuard(MutexGuard<'static, Option<CacheState>>);

impl std::ops::Deref for CacheGuard {
    type Target = CacheState;

    fn deref(&self) -> &CacheState {
        self.0.as_ref().expect("the cache state is made on lock")
    }
}

impl std::ops::DerefMut for CacheGuard {
    fn deref_mut(&mut self) -> &mut CacheState {
        self.0.as_mut().expect("the cache state is made on lock")
    }
}

fn lock_cache_state() -> CacheGuard {
    let mut state_guard = CACHE_STATE
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
    state_guard.get_or_insert_with(CacheState::default);
    CacheGuard(state_guard)
}

#[derive(Default)]
struct CacheState {
    unit_setting: UnitCacheSetting,
    unit_map: HashMap<PathBuf, CachedUnit>,
    used_memory_size: usize,
    wasted_memory_size: usize,
    is_cache_full: bool,
    start_time: i64,
    last_restart_time: i64,
    oom_restart_count: u64,
    hash_restart_count: u64,
    manual_restart_count: u64,
}

impl CacheState {
    /// Drops a file's unit; its memory counts as wasted until a restart.
    fn discard_unit(&mut self, file_path: &Path) -> bool {
        let Some(cached_entry) = self.unit_map.remove(file_path) else {
            return false;
        };
        self.used_memory_size = self.used_memory_size.saturating_sub(cached_entry.unit_size);
        self.wasted_memory_size += cached_entry.unit_size;
        true
    }

    fn restart_cache(&mut self) {
        self.unit_map.clear();
        self.used_memory_size = 0;
        self.wasted_memory_size = 0;
        self.is_cache_full = false;
        self.last_restart_time = read_unix_seconds();
        HIT_COUNT.store(0, Ordering::Relaxed);
        MISS_COUNT.store(0, Ordering::Relaxed);
    }
}

struct CachedUnit {
    file_stamp: FileStamp,
    compiled_script: Arc<CompiledScript>,
    unit_size: usize,
    /// When the file's stamp was last checked.
    validate_time: Instant,
    hit_count: u64,
    last_used_time: i64,
}

impl CachedUnit {
    fn note_hit(&mut self) {
        self.hit_count += 1;
        self.last_used_time = read_unix_seconds();
    }
}

fn read_unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed_time| elapsed_time.as_secs() as i64)
}

/// The OPcache functions' view of the cache.
struct UnitCacheControl;

impl CodeCacheControl for UnitCacheControl {
    fn read_cache_status(&self, include_scripts: bool) -> CodeCacheStatus {
        let cache_state = lock_cache_state();
        let unit_setting = cache_state.unit_setting;
        let now_time = Instant::now();
        let now_seconds = read_unix_seconds();
        let mut script_items = Vec::new();
        if include_scripts {
            use std::os::unix::ffi::OsStrExt;
            for (file_path, cached_entry) in &cache_state.unit_map {
                let checked_seconds = now_time
                    .duration_since(cached_entry.validate_time)
                    .as_secs() as i64;
                script_items.push(CachedScriptStatus {
                    full_path: file_path.as_os_str().as_bytes().to_vec(),
                    hit_count: cached_entry.hit_count,
                    memory_consumption: cached_entry.unit_size,
                    last_used_time: cached_entry.last_used_time,
                    modify_time: cached_entry.file_stamp.modify_seconds,
                    revalidate_time: now_seconds - checked_seconds
                        + unit_setting.revalidate_seconds as i64,
                });
            }
            script_items
                .sort_by(|left_item, right_item| left_item.full_path.cmp(&right_item.full_path));
        }
        CodeCacheStatus {
            memory_limit_size: unit_setting.memory_limit_size,
            used_memory_size: cache_state.used_memory_size,
            wasted_memory_size: cache_state.wasted_memory_size,
            is_cache_full: cache_state.is_cache_full,
            cached_script_count: cache_state.unit_map.len(),
            max_cached_key_count: unit_setting.max_unit_count,
            hit_count: HIT_COUNT.load(Ordering::Relaxed),
            miss_count: MISS_COUNT.load(Ordering::Relaxed),
            start_time: cache_state.start_time,
            last_restart_time: cache_state.last_restart_time,
            oom_restart_count: cache_state.oom_restart_count,
            hash_restart_count: cache_state.hash_restart_count,
            manual_restart_count: cache_state.manual_restart_count,
            script_items,
        }
    }

    fn invalidate_cached_script(&self, file_path: &Path, is_forced: bool) -> bool {
        let cached_stamp = {
            let cache_state = lock_cache_state();
            match cache_state.unit_map.get(file_path) {
                Some(cached_entry) => cached_entry.file_stamp,
                None => return false,
            }
        };
        let is_validating = lock_cache_state().unit_setting.is_validating_timestamps;
        if is_forced
            || !is_validating
            || FileStamp::read_file_stamp(file_path) != Some(cached_stamp)
        {
            lock_cache_state().discard_unit(file_path);
        }
        true
    }

    fn reset_code_cache(&self) {
        let mut cache_state = lock_cache_state();
        cache_state.restart_cache();
        cache_state.manual_restart_count += 1;
    }

    fn is_script_cached(&self, file_path: &Path) -> bool {
        let (cached_stamp, is_validating) = {
            let cache_state = lock_cache_state();
            match cache_state.unit_map.get(file_path) {
                Some(cached_entry) => (
                    cached_entry.file_stamp,
                    cache_state.unit_setting.is_validating_timestamps,
                ),
                None => return false,
            }
        };
        !is_validating || FileStamp::read_file_stamp(file_path) == Some(cached_stamp)
    }
}
