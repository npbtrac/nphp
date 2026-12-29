//! The runtime's piece for PHP's functions that print a value or make a
//! string from a format (epic 20, story 2): `src/text_functions.rs`, built
//! with no standard library, which `build.rs` compiles and links at
//! [`native_layout::TEXTS_RUNTIME_ADDRESS`]. Only a program whose script
//! can call one of them carries it, as it does the piece for arrays
//! (`arrays_runtime.rs`).
//!
//! The compiled code gives the addresses of a call's values, wherever they
//! are ([`nphp_call_text`]). A call with more of them, or by name, has its
//! values one after the other ([`nphp_call_text_list`]): the program puts
//! that routine's address in `TEXT_CALL_FIELD` when it starts.

#![no_std]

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
#[path = "../src/float_functions.rs"]
#[allow(dead_code)]
mod float_functions;
#[path = "../src/number_functions.rs"]
#[allow(dead_code)]
mod number_functions;
#[path = "../src/type_functions.rs"]
#[allow(dead_code)]
mod type_functions;
#[path = "../src/own_arguments.rs"]
#[allow(dead_code)]
mod own_arguments;
#[path = "../src/text_formats.rs"]
mod text_formats;
#[path = "../src/text_functions.rs"]
#[allow(dead_code)]
mod text_functions;
#[path = "../src/text_maker.rs"]
mod text_maker;
#[path = "../src/text_scans.rs"]
mod text_scans;
#[path = "../src/quick_texts.rs"]
mod quick_texts;
#[path = "../src/value_printers.rs"]
mod value_printers;
#[path = "../src/seeded_source.rs"]
#[allow(dead_code)]
mod seeded_source;
#[path = "../src/random_source.rs"]
#[allow(dead_code)]
mod random_source;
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
#[path = "site_places.rs"]
#[allow(dead_code)]
mod site_places;
#[path = "error_handlers.rs"]
#[allow(dead_code)]
mod error_handlers;
#[path = "../src/key_texts.rs"]
#[allow(dead_code)]
mod key_texts;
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
#[path = "../src/array_paths.rs"]
#[allow(dead_code)]
mod array_paths;
#[path = "array_items.rs"]
#[allow(dead_code)]
mod array_items;
#[path = "../src/name_hasher.rs"]
#[allow(dead_code)]
mod name_hasher;
#[path = "value_cells.rs"]
#[allow(dead_code)]
mod value_cells;
#[path = "number_cells.rs"]
#[allow(dead_code)]
mod number_cells;
#[path = "text_cells.rs"]
mod text_cells;
#[path = "runtime_support.rs"]
mod runtime_support;

use array_items::{ItemValue, KeyBlock};
use native_layout::{CALL_RULE_ADDRESS, STRICT_CALL_FACT};
use number_cells::NumberPair;
use own_arguments::OwnCall;
use quick_texts::call_quick_text;
use text_cells::{call_text_cells, give_item};
use value_cells::{ValueCell, view_cell};
use value_types::CallRule;

/// A function that prints or formats, by its number, with the addresses of
/// its values: gives the value's payload and its tag (what is in memory has
/// one use more), or the length of a message and `FAILED_CALL_TAG`.
/// `call_facts` has the count of values in its lowest byte, and
/// [`STRICT_CALL_FACT`].
///
/// # Safety
/// The first `call_facts & 0xFF` addresses are of cells with values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_text(
    first_cell: *const ValueCell,
    second_cell: *const ValueCell,
    third_cell: *const ValueCell,
    fourth_cell: *const ValueCell,
    function_number: i64,
    call_facts: u64,
) -> NumberPair {
    let argument_cells = [first_cell, second_cell, third_cell, fourth_cell];
    let text_call = OwnCall {
        function_number,
        argument_count: (call_facts & 0xFF) as u32,
        is_strict: call_facts & STRICT_CALL_FACT != 0,
    };
    // Safety: a function reads only the values it got.
    let read_argument =
        |argument_index: u32| unsafe { view_cell(argument_cells[argument_index as usize % 4]) };
    let make_text = |made_bytes: &[u8]| KeyBlock::copy_bytes(made_bytes).map(ItemValue::create_text);
    match call_quick_text(text_call, read_argument, make_text) {
        Some(given_item) => give_item(given_item),
        None => call_text_cells(text_call, &read_argument),
    }
}

/// The same function with its values in cells one after the other, however
/// many there are: the call's file kept whether it has `strict_types`.
///
/// # Safety
/// `argument_count` cells with values, of the program's memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_text_list(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_number: i64,
) -> NumberPair {
    let text_call = OwnCall {
        function_number,
        argument_count: argument_count as u32,
        // Safety: the field is in the program's memory.
        is_strict: unsafe { *(CALL_RULE_ADDRESS as *const u64) } == CallRule::StrictCode as u64,
    };
    // Safety: a function reads only the values it got.
    call_text_cells(text_call, &|argument_index| unsafe {
        view_cell(argument_cells.add(argument_index as usize))
    })
}
