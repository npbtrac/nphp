//! The runtime every compiled program carries: routines written in Rust
//! with no standard library, which nphp's build (`build.rs`) compiles
//! and links at [`native_layout::RUNTIME_ADDRESS`], and which nphp copies
//! into every program it compiles. The code nphp writes for a script
//! calls them as C functions (the System V calling convention).
//!
//! Every exported routine is named `nphp_...`; `build.rs` gives nphp
//! their addresses. The runtime keeps no state of its own: what it needs
//! is in the program's memory, at the addresses of [`native_layout`].

#![no_std]

#[path = "../src/native_layout.rs"]
#[allow(dead_code)]
mod native_layout;
#[path = "text_heap.rs"]
#[allow(dead_code)]
mod text_heap;

use native_layout::{CELL_TAG_OFFSET, HEAP_STATE_ADDRESS, TEXT_TAG, UNSET_TAG};
use text_heap::{HeapState, TextBlock};

/// The program's string heap.
fn find_heap_state() -> &'static mut HeapState {
    unsafe { &mut *(HEAP_STATE_ADDRESS as *mut HeapState) }
}

/// Lets go of the value in the 16-byte cell at `value_cell` (a string
/// may be freed) and leaves the cell with no value.
///
/// # Safety
/// `value_cell` is a cell of the program's memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_release_cell(value_cell: *mut u64) {
    unsafe {
        let tag_byte = (value_cell as *mut u8).add(CELL_TAG_OFFSET as usize);
        if *tag_byte == TEXT_TAG {
            text_heap::release_text(find_heap_state(), *value_cell as *mut TextBlock);
        }
        *tag_byte = UNSET_TAG;
    }
}

/// A block for a string of `text_length` bytes, used once; 0 when there
/// is no memory for it.
#[unsafe(no_mangle)]
pub extern "C" fn nphp_allocate_text(text_length: u64) -> *mut TextBlock {
    unsafe { text_heap::allocate_text(find_heap_state(), text_length) }
}

#[panic_handler]
fn handle_panic(_panic_info: &core::panic::PanicInfo) -> ! {
    // The runtime's code checks what could fail; if it ever panics, the
    // program stops as a script error does (exit code 255).
    unsafe {
        core::arch::asm!(
            "syscall",
            in("rax") 231i64, // exit_group
            in("rdi") 255i64,
            options(noreturn, nostack),
        );
    }
}

// The memory routines the compiled Rust code calls; with no C library,
// the runtime has its own.

/// # Safety
/// As C's `memcpy`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcpy(target_bytes: *mut u8, source_bytes: *const u8, byte_count: usize) -> *mut u8 {
    unsafe {
        core::arch::asm!(
            "rep movsb",
            inout("rcx") byte_count => _,
            inout("rdi") target_bytes => _,
            inout("rsi") source_bytes => _,
            options(nostack, preserves_flags),
        );
    }
    target_bytes
}

/// # Safety
/// As C's `memmove`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memmove(target_bytes: *mut u8, source_bytes: *const u8, byte_count: usize) -> *mut u8 {
    if (target_bytes as usize) <= (source_bytes as usize)
        || (target_bytes as usize) >= (source_bytes as usize) + byte_count
    {
        return unsafe { memcpy(target_bytes, source_bytes, byte_count) };
    }
    // Overlapping, the target after the source: copy backwards.
    unsafe {
        core::arch::asm!(
            "std",
            "rep movsb",
            "cld",
            inout("rcx") byte_count => _,
            inout("rdi") target_bytes.add(byte_count - 1) => _,
            inout("rsi") source_bytes.add(byte_count - 1) => _,
            options(nostack),
        );
    }
    target_bytes
}

/// # Safety
/// As C's `memset`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memset(target_bytes: *mut u8, fill_value: i32, byte_count: usize) -> *mut u8 {
    unsafe {
        core::arch::asm!(
            "rep stosb",
            inout("rcx") byte_count => _,
            inout("rdi") target_bytes => _,
            in("al") fill_value as u8,
            options(nostack, preserves_flags),
        );
    }
    target_bytes
}

/// # Safety
/// As C's `memcmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcmp(left_bytes: *const u8, right_bytes: *const u8, byte_count: usize) -> i32 {
    for byte_index in 0..byte_count {
        let (left_byte, right_byte) = unsafe {
            (
                core::ptr::read_volatile(left_bytes.add(byte_index)),
                core::ptr::read_volatile(right_bytes.add(byte_index)),
            )
        };
        if left_byte != right_byte {
            return i32::from(left_byte) - i32::from(right_byte);
        }
    }
    0
}

/// # Safety
/// As C's `bcmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bcmp(left_bytes: *const u8, right_bytes: *const u8, byte_count: usize) -> i32 {
    unsafe { memcmp(left_bytes, right_bytes, byte_count) }
}
