//! Counting the memory a request allocates, for `memory_get_usage()`.
//!
//! PHP reports the bytes its own allocator has handed out, not the memory
//! the operating system gave the process (which grows in page-sized jumps
//! and never shrinks). The `nphp` binary installs [`CountingAllocator`] as
//! its global allocator, so the same number is available here.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// The system allocator, counting the bytes currently allocated and the
/// most ever allocated at once.
pub struct CountingAllocator;

static ALLOCATED_SIZE: AtomicUsize = AtomicUsize::new(0);
static PEAK_SIZE: AtomicUsize = AtomicUsize::new(0);
static IS_COUNTING: AtomicBool = AtomicBool::new(false);

// SAFETY: every call is forwarded to `System` unchanged; only counters
// are updated around it.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, memory_layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract for `alloc` is passed on as is.
        let memory_pointer = unsafe { System.alloc(memory_layout) };
        if !memory_pointer.is_null() {
            add_allocated_size(memory_layout.size());
        }
        memory_pointer
    }

    unsafe fn alloc_zeroed(&self, memory_layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract for `alloc_zeroed` is passed on.
        let memory_pointer = unsafe { System.alloc_zeroed(memory_layout) };
        if !memory_pointer.is_null() {
            add_allocated_size(memory_layout.size());
        }
        memory_pointer
    }

    unsafe fn dealloc(&self, memory_pointer: *mut u8, memory_layout: Layout) {
        // SAFETY: the caller's contract for `dealloc` is passed on.
        unsafe { System.dealloc(memory_pointer, memory_layout) };
        ALLOCATED_SIZE.fetch_sub(memory_layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(
        &self,
        memory_pointer: *mut u8,
        memory_layout: Layout,
        new_size: usize,
    ) -> *mut u8 {
        // SAFETY: the caller's contract for `realloc` is passed on.
        let new_pointer = unsafe { System.realloc(memory_pointer, memory_layout, new_size) };
        if !new_pointer.is_null() {
            ALLOCATED_SIZE.fetch_sub(memory_layout.size(), Ordering::Relaxed);
            add_allocated_size(new_size);
        }
        new_pointer
    }
}

/// The bytes allocated now, or `None` when [`CountingAllocator`] isn't the
/// global allocator (in library tests, for example).
pub fn read_allocated_size() -> Option<usize> {
    IS_COUNTING
        .load(Ordering::Relaxed)
        .then(|| ALLOCATED_SIZE.load(Ordering::Relaxed))
}

/// The most bytes allocated at once since the start or the last
/// [`reset_peak_size`].
pub fn read_peak_size() -> Option<usize> {
    IS_COUNTING
        .load(Ordering::Relaxed)
        .then(|| PEAK_SIZE.load(Ordering::Relaxed))
}

/// `memory_reset_peak_usage()`: the peak becomes the current size.
pub fn reset_peak_size() {
    PEAK_SIZE.store(ALLOCATED_SIZE.load(Ordering::Relaxed), Ordering::Relaxed);
}

fn add_allocated_size(added_size: usize) {
    let allocated_size = ALLOCATED_SIZE.fetch_add(added_size, Ordering::Relaxed) + added_size;
    PEAK_SIZE.fetch_max(allocated_size, Ordering::Relaxed);
    if !IS_COUNTING.load(Ordering::Relaxed) {
        IS_COUNTING.store(true, Ordering::Relaxed);
    }
}
