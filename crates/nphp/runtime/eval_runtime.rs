//! The runtime's piece for code that arrives while the script runs
//! (`eval`): nphp's front end and interpreter, built with no standard
//! library, which `build.rs` compiles and links at
//! [`native_layout::EVAL_RUNTIME_ADDRESS`]. Only a program whose script
//! uses `eval` carries it.

#![no_std]

extern crate alloc;

#[path = "../src/name_lists.rs"]
#[allow(dead_code)]
mod name_lists;
#[path = "../src/native_layout.rs"]
#[allow(dead_code)]
mod native_layout;
#[path = "text_heap.rs"]
#[allow(dead_code)]
mod text_heap;
#[path = "../src/value_rules.rs"]
#[allow(dead_code)]
mod value_rules;
#[path = "../src/value_types.rs"]
#[allow(dead_code)]
mod value_types;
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
#[path = "extension_links.rs"]
#[allow(dead_code)]
mod extension_links;
#[path = "program_settings.rs"]
#[allow(dead_code)]
mod program_settings;
#[path = "../src/source_lexer.rs"]
#[allow(dead_code)]
mod source_lexer;
#[path = "../src/direct_lexer.rs"]
mod direct_lexer;
#[path = "../src/source_words.rs"]
mod source_words;
#[path = "../src/script_error.rs"]
#[allow(dead_code)]
mod script_error;
#[path = "../src/script_program.rs"]
#[allow(dead_code)]
mod script_program;
#[path = "../src/scope_names.rs"]
mod scope_names;
#[path = "../src/path_store.rs"]
mod path_store;
#[path = "../src/eval_code_store.rs"]
mod eval_code_store;
#[path = "../src/included_code.rs"]
mod included_code;
#[path = "../src/extension_registry.rs"]
#[allow(dead_code)]
mod extension_registry;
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
#[path = "../src/seeded_source.rs"]
mod seeded_source;
#[path = "../src/float_functions.rs"]
mod float_functions;
#[path = "../src/array_builders.rs"]
mod array_builders;
#[path = "../src/value_sorts.rs"]
#[allow(dead_code)]
mod value_sorts;
#[path = "../src/array_functions.rs"]
mod array_functions;
#[path = "../src/number_functions.rs"]
mod number_functions;
#[path = "../src/type_functions.rs"]
mod type_functions;
#[path = "../src/own_arguments.rs"]
mod own_arguments;
#[path = "../src/text_changes.rs"]
mod text_changes;
#[path = "../src/text_codes.rs"]
mod text_codes;
#[path = "../src/text_formats.rs"]
mod text_formats;
#[path = "../src/text_functions.rs"]
mod text_functions;
#[path = "../src/text_lists.rs"]
mod text_lists;
#[path = "../src/text_maker.rs"]
mod text_maker;
#[path = "../src/text_parts.rs"]
#[allow(dead_code)]
mod text_parts;
#[path = "../src/text_scans.rs"]
mod text_scans;
#[path = "../src/text_searches.rs"]
mod text_searches;
#[path = "../src/value_printers.rs"]
mod value_printers;
#[path = "text_cells.rs"]
mod text_cells;
#[path = "late_code.rs"]
mod late_code;
#[path = "../src/script_interpreter.rs"]
#[allow(dead_code)]
mod script_interpreter;
#[path = "error_handlers.rs"]
#[allow(dead_code)]
mod error_handlers;
#[path = "../src/array_blocks.rs"]
#[allow(dead_code)]
mod array_blocks;
#[path = "../src/closure_blocks.rs"]
#[allow(dead_code)]
mod closure_blocks;
#[path = "../src/item_scans.rs"]
#[allow(dead_code)]
mod item_scans;
#[path = "../src/reference_blocks.rs"]
#[allow(dead_code)]
mod reference_blocks;
#[path = "../src/walk_records.rs"]
#[allow(dead_code)]
mod walk_records;
#[path = "../src/program_walk.rs"]
mod program_walk;
#[path = "../src/shared_arguments.rs"]
mod shared_arguments;
#[path = "../src/shared_variables.rs"]
mod shared_variables;
#[path = "../src/scope_rules.rs"]
#[allow(dead_code)]
mod scope_rules;
#[path = "included_files.rs"]
#[allow(dead_code)]
mod included_files;
#[path = "../src/array_paths.rs"]
#[allow(dead_code)]
mod array_paths;
#[path = "array_items.rs"]
#[allow(dead_code)]
mod array_items;
#[path = "pointer_uses.rs"]
mod pointer_uses;
#[path = "item_crossing.rs"]
mod item_crossing;
#[path = "../src/key_texts.rs"]
#[allow(dead_code)]
mod key_texts;
#[path = "../src/name_hasher.rs"]
#[allow(dead_code)]
mod name_hasher;
#[path = "../src/slot_paths.rs"]
mod slot_paths;
#[path = "named_calls.rs"]
#[allow(dead_code)]
mod named_calls;
#[path = "call_places.rs"]
#[allow(dead_code)]
mod call_places;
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
#[path = "closure_calls.rs"]
#[allow(dead_code)]
mod closure_calls;
#[path = "function_names.rs"]
#[allow(dead_code)]
mod function_names;
#[path = "named_arguments.rs"]
#[allow(dead_code)]
mod named_arguments;
#[path = "constant_names.rs"]
#[allow(dead_code)]
mod constant_names;
#[path = "site_places.rs"]
#[allow(dead_code)]
mod site_places;
#[path = "eval_glue.rs"]
mod eval_glue;
#[path = "array_cells.rs"]
mod array_cells;
#[path = "number_cells.rs"]
#[allow(dead_code)]
mod number_cells;
#[path = "runtime_support.rs"]
mod runtime_support;

#[path = "../src/small_blocks.rs"]
mod small_blocks;

use core::alloc::{GlobalAlloc, Layout};
use small_blocks::{SmallBlocks, find_small_list, is_small_size};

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
/// interpreter counts its strings itself), and small pieces cut from
/// such blocks ([`small_blocks`]). Each larger allocation keeps its
/// block's address in the 8 bytes before it.
struct HeapAllocator;

/// The memory asked from the program's heap at a time for small pieces,
/// when it has no freed block for them.
const PIECE_SIZE: usize = 16 * 1024;

/// The smallest freed block of the heap that small pieces are cut from:
/// room for the largest small piece, with what the block's start may
/// lose to be on 16 bytes.
const SMALLEST_REUSED_SIZE: u64 = 1024;

/// The largest: a larger block is left for what asks for its size.
const LARGEST_REUSED_SIZE: u64 = 64 * 1024;

/// The lists of small pieces, made when they are first asked for.
#[inline(always)]
fn find_small_blocks() -> &'static mut SmallBlocks {
    // Safety: the field is the program's own, and only this function uses
    // it.
    let blocks_address =
        unsafe { *(native_layout::SMALL_BLOCKS_ADDRESS as *const *mut SmallBlocks) };
    if blocks_address.is_null() {
        return create_small_blocks();
    }
    // Safety: `create_small_blocks` made the lists, which are kept; the
    // program has one thread, and nobody keeps this reference.
    unsafe { &mut *blocks_address }
}

#[cold]
fn create_small_blocks() -> &'static mut SmallBlocks {
    let blocks_address = take_heap_piece(size_of::<SmallBlocks>()) as *mut SmallBlocks;
    // Safety: the piece is as large as asked, on 16 bytes and never freed;
    // the field is the program's own.
    unsafe {
        blocks_address.write(SmallBlocks::EMPTY_LISTS);
        *(native_layout::SMALL_BLOCKS_ADDRESS as *mut *mut SmallBlocks) = blocks_address;
        &mut *blocks_address
    }
}

/// `byte_count` bytes on 16 bytes, which are never freed.
fn take_heap_piece(byte_count: usize) -> *mut u8 {
    let heap_block = value_cells::allocate_uncounted(byte_count as u64 + 8);
    if heap_block.is_null() {
        eval_glue::report_memory_failure();
    }
    // Safety: the block has `byte_count + 8` bytes, which start on 8 bytes.
    unsafe {
        let block_bytes = text_heap::find_text_bytes(heap_block) as usize;
        block_bytes.next_multiple_of(16) as *mut u8
    }
}

/// A small piece when the lists have none: cut from a block the heap has
/// free, of whatever size from [`SMALLEST_REUSED_SIZE`] to
/// [`LARGEST_REUSED_SIZE`], and from a new block of [`PIECE_SIZE`] bytes
/// only when it has none ([`text_heap::take_piece_block`]). What a list
/// of the interpreter grew out of (the texts `eval` keeps, the steps of a
/// function) is such a block: nothing asks for its size again, so it
/// would stay in the heap's list, held and unused, while new memory was
/// asked for small pieces.
#[cold]
fn take_new_block(small_blocks: &mut SmallBlocks, byte_count: usize) -> *mut u8 {
    // Safety: the program's only heap state, and sizes of its lists.
    let (piece_block, block_size) = unsafe {
        text_heap::take_piece_block(
            value_cells::find_heap_state(),
            SMALLEST_REUSED_SIZE,
            LARGEST_REUSED_SIZE,
            PIECE_SIZE as u64,
        )
    };
    if piece_block.is_null() {
        eval_glue::report_memory_failure();
    }
    // A block starts on 8 bytes and a piece on 16; the sizes of small
    // pieces are whole numbers of 16 bytes.
    let piece_start = (piece_block as usize).next_multiple_of(16);
    let piece_end = (piece_block as usize + block_size as usize) / 16 * 16;
    // Safety: the block was just given, to nobody else, and is never
    // freed; the piece is inside it, on 16 bytes.
    unsafe { small_blocks.add_piece(piece_start as *mut u8, piece_end - piece_start) };
    small_blocks.take_block(byte_count)
}

#[global_allocator]
static HEAP_ALLOCATOR: HeapAllocator = HeapAllocator;

// Safety: each allocation is a block of its own, aligned as asked and as
// large as asked, never null (no memory ends the program), and given back
// only by `dealloc`.
unsafe impl GlobalAlloc for HeapAllocator {
    #[inline]
    unsafe fn alloc(&self, memory_layout: Layout) -> *mut u8 {
        if is_small_size(memory_layout.size(), memory_layout.align()) {
            let small_blocks = find_small_blocks();
            let small_block = small_blocks.take_block(memory_layout.size());
            if small_block.is_null() {
                return take_new_block(small_blocks, memory_layout.size());
            }
            return small_block;
        }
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
        let was_small = is_small_size(memory_layout.size(), memory_layout.align());
        let is_small = is_small_size(new_size, memory_layout.align());
        if was_small || is_small {
            if was_small
                && is_small
                && find_small_list(memory_layout.size()) == find_small_list(new_size)
            {
                return memory_address;
            }
            // Safety: the new size isn't 0 and fits the alignment (the
            // caller's promise); both are at least as large as what is
            // copied.
            unsafe {
                let new_layout = Layout::from_size_align_unchecked(new_size, memory_layout.align());
                let new_address = self.alloc(new_layout);
                core::ptr::copy_nonoverlapping(
                    memory_address,
                    new_address,
                    memory_layout.size().min(new_size),
                );
                self.dealloc(memory_address, memory_layout);
                return new_address;
            }
        }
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

    #[inline]
    unsafe fn dealloc(&self, memory_address: *mut u8, memory_layout: Layout) {
        if is_small_size(memory_layout.size(), memory_layout.align()) {
            // Safety: `alloc` gave it from the lists for this size.
            unsafe { find_small_blocks().give_block(memory_address, memory_layout.size()) };
            return;
        }
        // Safety: `alloc` gave this address, and kept its block's address
        // in the 8 bytes before it; the block is given back once.
        unsafe {
            let heap_block = *((memory_address as usize - 8) as *const *mut TextBlock);
            value_cells::release_uncounted(heap_block);
        }
    }
}
