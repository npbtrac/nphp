//! The runtime's piece for PHP's functions on arrays (epic 21, story 1):
//! `src/array_functions.rs`, built with no standard library, which
//! `build.rs` compiles and links at
//! [`native_layout::ARRAYS_RUNTIME_ADDRESS`]. Only a program whose script
//! can call one of them carries it: one the script names, or a function
//! whose name is known only when the script runs.
//!
//! The compiled code gives the addresses of a call's values, wherever they
//! are ([`nphp_call_array`]). A call by name has its values one after the
//! other ([`nphp_call_array_list`]): the program puts that routine's
//! address in `ARRAY_CALL_FIELD` when it starts.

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
#[path = "../src/array_functions.rs"]
mod array_functions;
#[path = "../src/array_looks.rs"]
mod array_looks;
#[path = "../src/quick_arrays.rs"]
mod quick_arrays;
#[path = "../src/number_functions.rs"]
#[allow(dead_code)]
mod number_functions;
#[path = "../src/type_functions.rs"]
#[allow(dead_code)]
mod type_functions;
#[path = "../src/own_arguments.rs"]
#[allow(dead_code)]
mod own_arguments;
#[path = "../src/seeded_source.rs"]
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
#[path = "array_cells.rs"]
mod array_cells;
#[path = "number_cells.rs"]
#[allow(dead_code)]
mod number_cells;
#[path = "runtime_support.rs"]
mod runtime_support;

use array_cells::call_with_cells;
use array_functions::{ArrayCall, pick_index};
use native_layout::{CALL_RULE_ADDRESS, DATA_ADDRESS};
use number_cells::NumberPair;
use quick_arrays::call_quick_array;
use random_source::RandomSource;
use array_items::ItemValue;
use value_cells::{ValueCell, view_cell};
use value_types::CallRule;

/// A function on arrays the script names, by its number, with the
/// addresses of its values: gives the value's payload and its tag (what is
/// in memory has one use more), or the length of a message and
/// `FAILED_CALL_TAG`. `call_facts` has the count of values in its lowest
/// byte, and [`STRICT_CALL_FACT`].
///
/// # Safety
/// The first `call_facts & 0xFF` addresses are of cells with values.
#[unsafe(no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn nphp_call_array(
    first_cell: *const ValueCell,
    second_cell: *const ValueCell,
    third_cell: *const ValueCell,
    call_facts: u64,
    function_number: i64,
) -> NumberPair {
    let argument_cells = [first_cell, second_cell, third_cell];
    let array_call = ArrayCall {
        function_number,
        argument_count: (call_facts & 0xFF) as u32,
        is_strict: call_facts & native_layout::STRICT_CALL_FACT != 0,
    };
    // Safety: a function reads only the values it got.
    unsafe {
        call_with_cells(array_call, &|argument_index| {
            view_cell(argument_cells[argument_index as usize % 3])
        })
    }
}

/// An entry of its own for each function: most calls are done here, with
/// nothing to tell the functions apart ([`call_quick_array`]).
macro_rules! create_array_entries {
    ($(extern "C" fn $entry_name:ident($function_number:ident);)*) => {
        $(
            /// As [`nphp_call_array`], of one function.
            ///
            /// # Safety
            /// As [`nphp_call_array`]'s.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $entry_name(
                first_cell: *const ValueCell,
                second_cell: *const ValueCell,
                third_cell: *const ValueCell,
                call_facts: u64,
            ) -> NumberPair {
                let argument_cells = [first_cell, second_cell, third_cell];
                let given_item = call_quick_array(
                    value_rules::$function_number,
                    call_facts as u8 as u32,
                    // Safety: a function reads only the values it got, and
                    // a value of an array is a cell.
                    |argument_index| unsafe {
                        &*(argument_cells[argument_index as usize % 3] as *const ItemValue)
                    },
                    |last_number| {
                        // Safety: the first field of the program's memory:
                        // what the compiled code's own numbers come from.
                        unsafe {
                            let random_state = DATA_ADDRESS as *mut u64;
                            let mut random_source = RandomSource::create_from_seed(*random_state);
                            let picked_index = pick_index(&mut random_source, last_number);
                            *random_state = random_source.find_state();
                            picked_index
                        }
                    },
                );
                if value_rules::gives_new_array(value_rules::$function_number) {
                    // The target's value, if it is still there, is let go of
                    // by the program's code.
                    ItemValue::take_spare_item();
                }
                match given_item {
                    Some(given_item) => {
                        let given_cell = given_item.into_cell();
                        number_cells::give_pair(given_cell.cell_payload, given_cell.cell_tag as u8)
                    }
                    // Safety: as this function's contract.
                    None => unsafe {
                        nphp_call_array(
                            first_cell,
                            second_cell,
                            third_cell,
                            call_facts,
                            value_rules::$function_number,
                        )
                    },
                }
            }
        )*
    };
}

create_array_entries! {
    extern "C" fn nphp_search_array(NAMED_SEARCH_FUNCTION);
    extern "C" fn nphp_find_array_key(SEARCH_FUNCTION);
    extern "C" fn nphp_has_array_key(NAMED_KEY_FUNCTION);
    extern "C" fn nphp_has_named_key(KEY_EXISTS_FUNCTION);
    extern "C" fn nphp_list_array_keys(LIST_KEYS_FUNCTION);
    extern "C" fn nphp_list_array_values(LIST_VALUES_FUNCTION);
    extern "C" fn nphp_find_first_key(FIRST_KEY_FUNCTION);
    extern "C" fn nphp_find_last_key(LAST_KEY_FUNCTION);
    extern "C" fn nphp_find_first_value(FIRST_VALUE_FUNCTION);
    extern "C" fn nphp_find_last_value(LAST_VALUE_FUNCTION);
    extern "C" fn nphp_check_array_list(IS_LIST_FUNCTION);
    extern "C" fn nphp_count_array_values(COUNT_VALUES_FUNCTION);
    extern "C" fn nphp_add_array_values(SUM_FUNCTION);
    extern "C" fn nphp_multiply_array_values(PRODUCT_FUNCTION);
    extern "C" fn nphp_collect_array_column(COLUMN_FUNCTION);
    extern "C" fn nphp_pick_array_keys(PICK_KEYS_FUNCTION);
    extern "C" fn nphp_create_number_range(RANGE_FUNCTION);
    extern "C" fn nphp_plan_listed_keys(PLAN_KEYS_LOOK);
    extern "C" fn nphp_plan_listed_values(PLAN_VALUES_LOOK);
    extern "C" fn nphp_plan_value_counts(PLAN_COUNTS_LOOK);
    extern "C" fn nphp_count_matching_keys(PLAN_MATCHES_LOOK);
    extern "C" fn nphp_plan_row_column(PLAN_COLUMN_LOOK);
    extern "C" fn nphp_plan_indexed_rows(PLAN_ROWS_LOOK);
    extern "C" fn nphp_plan_number_range(PLAN_RANGE_LOOK);
    extern "C" fn nphp_plan_float_range(PLAN_FLOATS_LOOK);
    extern "C" fn nphp_read_listed_key(READ_KEYS_LOOK);
    extern "C" fn nphp_read_listed_value(READ_VALUES_LOOK);
    extern "C" fn nphp_read_value_count(READ_COUNTS_LOOK);
    extern "C" fn nphp_read_row_column(READ_COLUMN_LOOK);
    extern "C" fn nphp_read_indexed_row(READ_ROWS_LOOK);
    extern "C" fn nphp_read_range_number(READ_RANGE_LOOK);
    extern "C" fn nphp_read_range_float(READ_FLOATS_LOOK);
    extern "C" fn nphp_count_result_items(COUNT_RESULT_LOOK);
    extern "C" fn nphp_count_range_items(COUNT_RANGE_LOOK);
    extern "C" fn nphp_add_value_counts(SUM_COUNTS_LOOK);
    extern "C" fn nphp_keep_made_array(KEEP_ARRAY_LOOK);
    extern "C" fn nphp_has_joined_key(JOINED_KEY_LOOK);
}

/// The same function with its values in cells one after the other, however
/// many there are: the call's file kept whether it has `strict_types`.
///
/// # Safety
/// `argument_count` cells with values, of the program's memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_array_list(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_number: i64,
) -> NumberPair {
    let array_call = ArrayCall {
        function_number,
        argument_count: argument_count as u32,
        // Safety: the field is in the program's memory.
        is_strict: unsafe { *(CALL_RULE_ADDRESS as *const u64) } == CallRule::StrictCode as u64,
    };
    // Safety: a function reads only the values it got.
    unsafe {
        call_with_cells(array_call, &|argument_index| {
            view_cell(argument_cells.add(argument_index as usize))
        })
    }
}
