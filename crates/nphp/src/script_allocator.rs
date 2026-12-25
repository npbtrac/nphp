//! nphp's memory: small pieces from lists of the thread that runs a script
//! ([`crate::small_blocks`]), the rest from the system. A thread that only
//! talks to clients shares one set of lists with the others like it.

use crate::small_blocks::{SmallBlocks, find_small_list, is_small_size};
use core::cell::{Cell, UnsafeCell};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;

/// The memory asked from the system at a time for small pieces.
const PIECE_SIZE: usize = 32 * 1024;

pub struct ScriptAllocator;

#[global_allocator]
static SCRIPT_ALLOCATOR: ScriptAllocator = ScriptAllocator;

/// A thread's lists, when it keeps its own.
struct ThreadBlocks {
    keeps_blocks: Cell<bool>,
    small_blocks: UnsafeCell<SmallBlocks>,
}

thread_local! {
    static THREAD_BLOCKS: ThreadBlocks = const {
        ThreadBlocks {
            keeps_blocks: Cell::new(false),
            small_blocks: UnsafeCell::new(SmallBlocks::EMPTY_LISTS),
        }
    };
}

/// The lists of the threads that keep none.
struct SharedBlocks(SmallBlocks);

// Safety: its pieces are memory of the process, which any thread may use,
// and only the holder of the lock reaches them.
unsafe impl Send for SharedBlocks {}

static SHARED_BLOCKS: Mutex<SharedBlocks> = Mutex::new(SharedBlocks(SmallBlocks::EMPTY_LISTS));

/// Makes the thread keep lists of its own from now on. What it keeps is
/// lost when it ends, so only the threads that run scripts do: they are as
/// many as nphp started with, and end with it.
pub fn keep_thread_blocks() {
    THREAD_BLOCKS.with(|thread_blocks| thread_blocks.keeps_blocks.set(true));
}

/// Runs `run_work` with lists of the thread's own, and leaves it with the
/// shared ones after: for a thread that works for others. Memory must go
/// back to the lists it came from: what `run_work` makes for another thread
/// would leave this one's lists a little emptier each time.
pub fn with_thread_blocks<Outcome>(run_work: impl FnOnce() -> Outcome) -> Outcome {
    THREAD_BLOCKS.with(|thread_blocks| thread_blocks.keeps_blocks.set(true));
    let work_outcome = run_work();
    THREAD_BLOCKS.with(|thread_blocks| thread_blocks.keeps_blocks.set(false));
    work_outcome
}

/// Runs `use_blocks` with the thread's lists.
#[inline(always)]
fn with_small_blocks<Outcome>(use_blocks: impl Fn(&mut SmallBlocks) -> Outcome) -> Outcome {
    THREAD_BLOCKS.with(|thread_blocks| {
        if thread_blocks.keeps_blocks.get() {
            // Safety: only this thread reaches its lists, and
            // `use_blocks` allocates nothing but from the system, so it
            // never comes back here.
            return use_blocks(unsafe { &mut *thread_blocks.small_blocks.get() });
        }
        use_shared_blocks(use_blocks)
    })
}

#[cold]
fn use_shared_blocks<Outcome>(use_blocks: impl Fn(&mut SmallBlocks) -> Outcome) -> Outcome {
    // Nothing panics while it holds the lock.
    let mut shared_blocks = SHARED_BLOCKS
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
    use_blocks(&mut shared_blocks.0)
}

/// A small piece when the lists have none: cut from more memory.
#[cold]
fn take_new_block(small_blocks: &mut SmallBlocks, byte_count: usize) -> *mut u8 {
    // Safety: the size isn't 0.
    let piece_start = unsafe { System.alloc(Layout::from_size_align_unchecked(PIECE_SIZE, 16)) };
    if piece_start.is_null() {
        return piece_start;
    }
    // Safety: the piece was just given, on 16 bytes, and is never freed.
    unsafe { small_blocks.add_piece(piece_start, PIECE_SIZE) };
    small_blocks.take_block(byte_count)
}

// Safety: memory of a small size and alignment comes from the lists, whose
// pieces are as large as asked and on 8 bytes, and goes back to them (its
// layout says which it is); the rest is the system's.
unsafe impl GlobalAlloc for ScriptAllocator {
    #[inline]
    unsafe fn alloc(&self, memory_layout: Layout) -> *mut u8 {
        if !is_small_size(memory_layout.size(), memory_layout.align()) {
            // Safety: the caller's promise is the same.
            return unsafe { System.alloc(memory_layout) };
        }
        with_small_blocks(|small_blocks| {
            let small_block = small_blocks.take_block(memory_layout.size());
            if small_block.is_null() {
                return take_new_block(small_blocks, memory_layout.size());
            }
            small_block
        })
    }

    #[inline]
    unsafe fn dealloc(&self, memory_address: *mut u8, memory_layout: Layout) {
        if !is_small_size(memory_layout.size(), memory_layout.align()) {
            // Safety: the caller's promise is the same.
            return unsafe { System.dealloc(memory_address, memory_layout) };
        }
        with_small_blocks(|small_blocks| {
            // Safety: `alloc` gave it from such lists for this size.
            unsafe { small_blocks.give_block(memory_address, memory_layout.size()) };
        });
    }

    unsafe fn alloc_zeroed(&self, memory_layout: Layout) -> *mut u8 {
        if !is_small_size(memory_layout.size(), memory_layout.align()) {
            // Safety: the caller's promise is the same.
            return unsafe { System.alloc_zeroed(memory_layout) };
        }
        // Safety: as above; the memory is as large as the layout.
        unsafe {
            let small_block = self.alloc(memory_layout);
            if !small_block.is_null() {
                small_block.write_bytes(0, memory_layout.size());
            }
            small_block
        }
    }

    unsafe fn realloc(
        &self,
        memory_address: *mut u8,
        memory_layout: Layout,
        new_size: usize,
    ) -> *mut u8 {
        let alignment = memory_layout.align();
        let was_small = is_small_size(memory_layout.size(), alignment);
        let is_small = is_small_size(new_size, alignment);
        if was_small
            && is_small
            && find_small_list(memory_layout.size()) == find_small_list(new_size)
        {
            return memory_address;
        }
        if !was_small && !is_small {
            // Safety: the memory is the system's, and the caller's promise
            // is the same.
            return unsafe { System.realloc(memory_address, memory_layout, new_size) };
        }
        // Safety: the new size isn't 0 and fits the alignment (the caller's
        // promise); both are at least as large as what is copied.
        unsafe {
            let new_layout = Layout::from_size_align_unchecked(new_size, alignment);
            let new_address = self.alloc(new_layout);
            if !new_address.is_null() {
                core::ptr::copy_nonoverlapping(
                    memory_address,
                    new_address,
                    memory_layout.size().min(new_size),
                );
                self.dealloc(memory_address, memory_layout);
            }
            new_address
        }
    }
}
