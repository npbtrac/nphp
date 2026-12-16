//! The runtime's piece for code that arrives while the script runs
//! (`eval`): nphp's front end and interpreter, built with no standard
//! library, which `build.rs` compiles and links at
//! [`native_layout::EVAL_RUNTIME_ADDRESS`]. Only a program whose script
//! uses `eval` carries it.

#![no_std]

extern crate alloc;

#[path = "../src/native_layout.rs"]
#[allow(dead_code)]
mod native_layout;
#[path = "text_heap.rs"]
#[allow(dead_code)]
mod text_heap;
#[path = "../src/value_rules.rs"]
#[allow(dead_code)]
mod value_rules;
#[path = "../src/script_clock.rs"]
#[allow(dead_code)]
mod script_clock;
#[path = "../src/script_memory.rs"]
#[allow(dead_code)]
mod script_memory;
#[path = "../src/php_messages.rs"]
#[allow(dead_code)]
mod php_messages;
#[path = "../src/php_settings.rs"]
#[allow(dead_code)]
mod php_settings;
#[path = "program_settings.rs"]
#[allow(dead_code)]
mod program_settings;
#[path = "../src/source_lexer.rs"]
#[allow(dead_code)]
mod source_lexer;
#[path = "../src/script_error.rs"]
#[allow(dead_code)]
mod script_error;
#[path = "../src/script_program.rs"]
#[allow(dead_code)]
mod script_program;
#[path = "../src/script_reader.rs"]
#[allow(dead_code)]
mod script_reader;
#[path = "../src/script_bytecode.rs"]
#[allow(dead_code)]
mod script_bytecode;
#[path = "../src/script_value.rs"]
#[allow(dead_code)]
mod script_value;
#[path = "../src/random_source.rs"]
#[allow(dead_code)]
mod random_source;
#[path = "../src/script_interpreter.rs"]
#[allow(dead_code)]
mod script_interpreter;
#[path = "error_handlers.rs"]
#[allow(dead_code)]
mod error_handlers;
#[path = "value_cells.rs"]
#[allow(dead_code)]
mod value_cells;
#[path = "eval_output.rs"]
mod eval_output;
#[path = "source_files.rs"]
mod source_files;
#[path = "variable_names.rs"]
#[allow(dead_code)]
mod variable_names;
#[path = "function_names.rs"]
#[allow(dead_code)]
mod function_names;
#[path = "constant_names.rs"]
#[allow(dead_code)]
mod constant_names;
#[path = "site_places.rs"]
#[allow(dead_code)]
mod site_places;
#[path = "eval_glue.rs"]
mod eval_glue;
#[path = "runtime_support.rs"]
mod runtime_support;

use core::alloc::{GlobalAlloc, Layout};

/// The standard `alloc` is built for unwinding, and names this; with
/// `panic=abort` nothing unwinds, so it is never reached.
#[unsafe(no_mangle)]
pub extern "C" fn _Unwind_Resume() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

use text_heap::TextBlock;

/// The memory of the front end and the interpreter: blocks of the
/// program's string heap, which it doesn't count as strings (the
/// interpreter counts its strings itself). Each allocation keeps its
/// block's address in the 8 bytes before it.
struct HeapAllocator;

#[global_allocator]
static HEAP_ALLOCATOR: HeapAllocator = HeapAllocator;

// Safety: each allocation is a block of its own, aligned as asked and as
// large as asked, never null (no memory ends the program), and given back
// only by `dealloc`.
unsafe impl GlobalAlloc for HeapAllocator {
    unsafe fn alloc(&self, memory_layout: Layout) -> *mut u8 {
        let alignment = memory_layout.align().max(8);
        let block_size = memory_layout.size() + alignment;
        let heap_block = value_cells::allocate_uncounted(block_size as u64);
        if heap_block.is_null() {
            // Returning null would end in a panic, which exits with no
            // message and loses what the script printed.
            eval_glue::report_memory_failure();
        }
        // Safety: the block has `block_size` bytes, starting on 8 bytes:
        // rounding the address up to the alignment, past the 8 bytes kept
        // for the block's address, uses at most `alignment` of them (a
        // multiple of 8), so the allocation's `size` bytes fit after.
        unsafe {
            let block_bytes = text_heap::find_text_bytes(heap_block);
            let memory_address = (block_bytes as usize + 8).next_multiple_of(alignment);
            *((memory_address - 8) as *mut *mut TextBlock) = heap_block;
            memory_address as *mut u8
        }
    }

    /// Memory that grows bit by bit (a string's, with `.=`) is made larger
    /// where it is when its block allows it, and is copied otherwise.
    unsafe fn realloc(
        &self,
        memory_address: *mut u8,
        memory_layout: Layout,
        new_size: usize,
    ) -> *mut u8 {
        // Safety: `alloc` gave this address, and kept its block's address
        // in the 8 bytes before it. A block that moves goes from one page
        // boundary to another, so the memory stays as far into it, and
        // aligned (no alignment here is over a page).
        unsafe {
            let heap_block = *((memory_address as usize - 8) as *const *mut TextBlock);
            let memory_offset = memory_address as usize - heap_block as usize;
            let used_size = memory_offset - text_heap::TEXT_HEADER_SIZE as usize + new_size;
            let grown_block = text_heap::resize_block(heap_block, used_size as u64);
            if !grown_block.is_null() {
                let grown_address = grown_block as usize + memory_offset;
                *((grown_address - 8) as *mut *mut TextBlock) = grown_block;
                return grown_address as *mut u8;
            }
            let new_layout = Layout::from_size_align_unchecked(new_size, memory_layout.align());
            let new_address = self.alloc(new_layout);
            core::ptr::copy_nonoverlapping(
                memory_address,
                new_address,
                memory_layout.size().min(new_size),
            );
            self.dealloc(memory_address, memory_layout);
            new_address
        }
    }

    unsafe fn dealloc(&self, memory_address: *mut u8, _memory_layout: Layout) {
        // Safety: `alloc` gave this address, and kept its block's address
        // in the 8 bytes before it; the block is given back once.
        unsafe {
            let heap_block = *((memory_address as usize - 8) as *const *mut TextBlock);
            value_cells::release_uncounted(heap_block);
        }
    }
}
