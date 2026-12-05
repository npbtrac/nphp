//! The compiled-code cache, as the OPcache functions see it.
//!
//! A long-running server keeps every file's compiled unit (see
//! `nphp_vm::unit_cache`). nphp doesn't use PHP's OPcache extension, but
//! applications call its functions (`opcache_invalidate()` after a file
//! is rewritten, `opcache_get_status()` in WordPress's Site Health), so
//! the `Zend OPcache` extension answers them from this cache. The engine
//! registers the cache when it is running ([`register_code_cache`]); on the
//! command line, where PHP's OPcache is off (`opcache.enable_cli=0`), none
//! is registered and the functions return false, as PHP's do.

use std::path::Path;
use std::sync::OnceLock;

/// The numbers `opcache_get_status()` reports.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CodeCacheStatus {
    /// The memory the cache may use (`opcache.memory_consumption`).
    pub memory_limit_size: usize,
    /// What the cached units take.
    pub used_memory_size: usize,
    /// What invalidated units took, until the next restart.
    pub wasted_memory_size: usize,
    /// Whether a unit didn't fit (`cache_full`).
    pub is_cache_full: bool,
    pub cached_script_count: usize,
    /// `opcache.max_accelerated_files`.
    pub max_cached_key_count: usize,
    pub hit_count: u64,
    pub miss_count: u64,
    /// When the cache started and last restarted (Unix seconds; 0 when it
    /// never restarted).
    pub start_time: i64,
    pub last_restart_time: i64,
    pub oom_restart_count: u64,
    pub hash_restart_count: u64,
    pub manual_restart_count: u64,
    /// One entry per cached file, when asked for.
    pub script_items: Vec<CachedScriptStatus>,
}

/// One cached file, for `opcache_get_status()['scripts']`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CachedScriptStatus {
    pub full_path: Vec<u8>,
    pub hit_count: u64,
    pub memory_consumption: usize,
    /// When it was last used, and the file's modification time (Unix
    /// seconds).
    pub last_used_time: i64,
    pub modify_time: i64,
    /// When its timestamp is checked next (Unix seconds).
    pub revalidate_time: i64,
}

/// The cache's control, as the OPcache functions use it.
pub trait CodeCacheControl: Sync {
    /// The numbers of `opcache_get_status()`; with `include_scripts`, the
    /// cached files too.
    fn read_cache_status(&self, include_scripts: bool) -> CodeCacheStatus;

    /// `opcache_invalidate()`: drops the file's unit when `is_forced`, when
    /// timestamps aren't checked, or when the file changed since it was
    /// compiled. False when the file isn't cached.
    fn invalidate_cached_script(&self, file_path: &Path, is_forced: bool) -> bool;

    /// `opcache_reset()`: drops every unit.
    fn reset_code_cache(&self);

    /// `opcache_is_script_cached()`: whether the file is cached (and, when
    /// timestamps are checked, unchanged).
    fn is_script_cached(&self, file_path: &Path) -> bool;
}

static CODE_CACHE: OnceLock<&'static dyn CodeCacheControl> = OnceLock::new();

/// The engine's cache is running (a server): the OPcache functions use it.
pub fn register_code_cache(code_cache: &'static dyn CodeCacheControl) {
    let _ = CODE_CACHE.set(code_cache);
}

/// The running cache, if any.
pub fn find_code_cache() -> Option<&'static dyn CodeCacheControl> {
    CODE_CACHE.get().copied()
}
