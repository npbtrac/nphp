//! The runtime's piece for PHP's functions on numbers (epic 20, story 6):
//! `src/number_functions.rs`, built with no standard library, which
//! `build.rs` compiles and links at
//! [`native_layout::NUMBERS_RUNTIME_ADDRESS`]. Only a program whose script
//! can call one of them carries it: one the script names, or a function
//! whose name is known only when the script runs.
//!
//! The compiled code calls the functions scripts use most through entries
//! of their own, and the others through [`nphp_call_number`]. The piece
//! for names calls that one too: the program puts its address in
//! `NUMBER_CALL_FIELD` when it starts.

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
mod float_functions;
#[path = "../src/number_functions.rs"]
mod number_functions;
#[path = "../src/type_functions.rs"]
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
#[path = "number_cells.rs"]
mod number_cells;
#[path = "runtime_support.rs"]
mod runtime_support;

use native_layout::{
    CALL_RULE_ADDRESS, DATA_ADDRESS, FAILED_CALL_TAG, FALSE_TAG, FLOAT_TAG, INTEGER_TAG, NULL_TAG, TEXT_TAG, UNSET_TAG,
};
use number_cells::{NumberPair, call_number, create_text_block, give_number, give_pair, give_quickly, give_text};
use number_functions::{
    DIGIT_GROUP_SIZE, GivenNumber, NumberCall, count_shifted_digits, make_digit_group, call_number_function, call_quick_function, takes_random_number,
    convert_shown_value, write_digits,
};
use random_source::{RandomSource, measure_range};
use text_heap::TextBlock;
use value_cells::{
    ValueCell, append_frame_views, copy_cell, find_heap_state, find_stop_kind, keep_notices, read_tag,
    view_cell, write_failure, write_stop,
};
use value_types::CallRule;
use value_rules::{FunctionFailure, GREATEST_FUNCTION, LEAST_FUNCTION, NumberValue, ValueBuffer, ValueView, find_own_name};

/// A number function the script names, by its number: gives the value's
/// payload and its tag (a string counted once more), or the length of a
/// message and [`FAILED_CALL_TAG`].
///
/// # Safety
/// `argument_count` cells with values, of the program's memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_number(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_number: i64,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe { call_known_number(function_number, argument_cells, argument_count) }
}

/// `rand(first_number, second_number)` after the script gave a seed.
#[unsafe(no_mangle)]
pub extern "C" fn nphp_pick_seeded(first_number: i64, second_number: i64) -> i64 {
    let low_value = first_number.min(second_number);
    let high_value = first_number.max(second_number);
    // All of it in this entry, with no call of `pick_seeded`.
    seeded_source::use_seeded(|seeded_source| {
        seeded_source.pick_from(low_value, measure_range(low_value, high_value))
    })
    .unwrap_or(low_value)
}

/// An entry of its own for each function a script may name: with the
/// function known, only its own rules are in the entry. (`build.rs` finds
/// the entries by their `extern "C" fn` below.)
macro_rules! create_cell_entries {
    ($(extern "C" fn $entry_name:ident($function_number:ident);)*) => {
        $(
            /// As [`nphp_call_number`], of one function.
            ///
            /// # Safety
            /// As [`nphp_call_number`]'s.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $entry_name(
                argument_cells: *const ValueCell,
                argument_count: u64,
            ) -> NumberPair {
                // Safety: as this function's contract.
                unsafe {
                    call_known_number(
                        value_rules::$function_number,
                        argument_cells,
                        argument_count,
                    )
                }
            }
        )*
    };
}

create_cell_entries! {
    extern "C" fn nphp_call_round(ROUND_FUNCTION);
    extern "C" fn nphp_call_raise(RAISE_FUNCTION);
    extern "C" fn nphp_call_least(LEAST_PAIR_FUNCTION);
    extern "C" fn nphp_call_greatest(GREATEST_PAIR_FUNCTION);
    extern "C" fn nphp_call_least_list(LEAST_FUNCTION);
    extern "C" fn nphp_call_greatest_list(GREATEST_FUNCTION);
    extern "C" fn nphp_call_read_binary(READ_BINARY_FUNCTION);
    extern "C" fn nphp_call_read_hex(READ_HEX_FUNCTION);
    extern "C" fn nphp_call_read_octal(READ_OCTAL_FUNCTION);
    extern "C" fn nphp_call_read_whole(INTEGER_VALUE_FUNCTION);
}

/// An entry of its own for each function that writes a number in a base. A
/// digit string goes over the string in the call's target, when nothing
/// else uses it and it has the room: that one is let go of next, and a loop
/// then asks for no memory. `target_cell` is null when the target's cell
/// holds no string.
macro_rules! create_digit_entries {
    ($(extern "C" fn $entry_name:ident($function_number:ident);)*) => {
        $(
            /// As [`nphp_call_number`], of one function.
            ///
            /// # Safety
            /// As [`nphp_call_number`]'s; `target_cell` is null, or the
            /// call's target.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $entry_name(
                argument_cells: *const ValueCell,
                argument_count: u64,
                target_cell: *mut ValueCell,
            ) -> NumberPair {
                // Safety: as this function's contract.
                unsafe {
                    let digit_pair = give_shifted_digits(
                        value_rules::$function_number,
                        argument_cells,
                        argument_count,
                        target_cell,
                    );
                    // Out of line: this entry then keeps few registers.
                    digit_pair.unwrap_or_else(|| {
                        call_other_way(
                            argument_cells,
                            argument_count,
                            value_rules::$function_number,
                        )
                    })
                }
            }
        )*
    };
}

create_digit_entries! {
    extern "C" fn nphp_call_write_binary(WRITE_BINARY_FUNCTION);
    extern "C" fn nphp_call_write_hex(WRITE_HEX_FUNCTION);
    extern "C" fn nphp_call_write_octal(WRITE_OCTAL_FUNCTION);
    extern "C" fn nphp_call_convert_base(CONVERT_BASE_FUNCTION);
}

/// An entry of its own for each function that writes a whole number in a
/// base, for a number the compiled code has in a register: nothing says
/// what its argument is, as it can be nothing else.
macro_rules! create_whole_entries {
    ($(extern "C" fn $entry_name:ident($function_number:ident, $base_shift:literal);)*) => {
        $(
            /// The digits of `shown_number`, as [`nphp_call_write_hex`]'s.
            ///
            /// # Safety
            /// `target_cell` is null, or the call's target.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $entry_name(
                shown_number: u64,
                target_cell: *mut ValueCell,
            ) -> NumberPair {
                // Safety: as this function's contract.
                unsafe {
                    write_shifted_text::<$base_shift>(shown_number, target_cell).unwrap_or_else(
                        || {
                            let argument_cell = ValueCell {
                                cell_payload: shown_number,
                                cell_tag: u64::from(INTEGER_TAG),
                            };
                            call_other_way(&argument_cell, 1, value_rules::$function_number)
                        },
                    )
                }
            }
        )*
    };
}

create_whole_entries! {
    extern "C" fn nphp_write_whole_binary(WRITE_BINARY_FUNCTION, 1);
    extern "C" fn nphp_write_whole_octal(WRITE_OCTAL_FUNCTION, 3);
    extern "C" fn nphp_write_whole_hex(WRITE_HEX_FUNCTION, 4);
}

/// An entry for each function that gives a float for floats alone, with no
/// warning and no error: its numbers come in xmm0 and xmm1, and what it
/// gives goes back in xmm0.
macro_rules! create_float_entries {
    ($(extern "C" fn $entry_name:ident($($float_name:ident),*) => $given_float:expr;)*) => {
        $(
            /// The function on floats alone.
            #[unsafe(no_mangle)]
            pub extern "C" fn $entry_name($($float_name: f64),*) -> f64 {
                $given_float
            }
        )*
    };
}

create_float_entries! {
    extern "C" fn nphp_find_exponential(x) => float_functions::find_exponential(x);
    extern "C" fn nphp_find_natural_log(x) => float_functions::find_natural_log(x);
    extern "C" fn nphp_find_common_log(x) => float_functions::find_common_log(x);
    extern "C" fn nphp_find_hypotenuse(x, y) => float_functions::find_hypotenuse(x, y);
    extern "C" fn nphp_find_remainder(x, y) => float_functions::find_remainder(x, y);
    extern "C" fn nphp_raise_float(x, y) => value_rules::float_power::raise_power(x, y);
    extern "C" fn nphp_round_float(x) => number_functions::round_float(x, 0, number_functions::HALF_UP_MODE);
    extern "C" fn nphp_round_down(x) => float_functions::round_down(x);
    extern "C" fn nphp_round_up(x) => float_functions::round_up(x);
}

/// The entry of one function: on the values it usually gets, all of the
/// work is in it, as `function_number` is a constant there.
///
/// # Safety
/// As [`nphp_call_number`]'s.
#[inline(always)]
unsafe fn call_known_number(
    function_number: i64,
    argument_cells: *const ValueCell,
    argument_count: u64,
) -> NumberPair {
    // (Of 32 bits as below, so that the entry's own code knows it is not 1.)
    if argument_count as u32 == 1 && matches!(function_number, LEAST_FUNCTION | GREATEST_FUNCTION)
    {
        // Safety: as this function's contract.
        return unsafe { find_array_end(function_number, argument_cells) };
    }
    let number_call = NumberCall {
        function_number,
        argument_count: argument_count as u32,
        // The usual values need no conversion: [`call_number`] asks.
        is_strict: false,
    };
    // The numbers with no seed are of the row the compiled code's are.
    let random_state = DATA_ADDRESS as *mut u64;
    // Safety: the first field of the program's memory.
    let mut random_source = RandomSource::create_from_seed(unsafe { *random_state });
    let quick_number = call_quick_function(
        number_call,
        // Safety: a function reads only the values it got.
        |argument_index| unsafe { view_cell(argument_cells.add(argument_index as usize)) },
        &mut random_source,
    );
    if takes_random_number(function_number) {
        // Safety: as above.
        unsafe { *random_state = random_source.find_state() };
    }
    match quick_number {
        // Safety: as this function's contract.
        Some(given_number) => unsafe { give_quickly(given_number, argument_cells) },
        // Safety: as this function's contract.
        None => unsafe { call_number(number_call, argument_cells) },
    }
}

/// `min` or `max` of one value, an array: apart from the entries, which
/// need no registers of their own for a few numbers then.
///
/// # Safety
/// As [`nphp_call_number`]'s, with one cell.
#[inline(never)]
unsafe fn find_array_end(function_number: i64, argument_cells: *const ValueCell) -> NumberPair {
    let number_call = NumberCall {
        function_number,
        argument_count: 1,
        is_strict: false,
    };
    // Safety: as this function's contract; neither function takes a
    // random number.
    unsafe {
        let quick_number = call_quick_function(
            number_call,
            |_| view_cell(argument_cells),
            &mut RandomSource::create_from_seed(0),
        );
        match quick_number {
            Some(given_number) => give_quickly(given_number, argument_cells),
            None => call_number(number_call, argument_cells),
        }
    }
}

/// [`nphp_call_number`] for the values a function seldom gets.
///
/// # Safety
/// As [`nphp_call_number`]'s.
#[cold]
#[inline(never)]
unsafe fn call_other_way(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_number: i64,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe { nphp_call_number(argument_cells, argument_count, function_number) }
}

/// The string of a function that gives a whole number's digits in base 2,
/// 8 or 16, written right into its block; `None`, with nothing done, for
/// any other call.
///
/// # Safety
/// As [`nphp_call_write_hex`]'s.
#[inline(always)]
unsafe fn give_shifted_digits(
    function_number: i64,
    argument_cells: *const ValueCell,
    argument_count: u64,
    target_cell: *mut ValueCell,
) -> Option<NumberPair> {
    let quick_number = call_quick_function(
        NumberCall {
            function_number,
            argument_count: argument_count as u32,
            is_strict: false,
        },
        // Safety: a function reads only the values it got.
        |argument_index| unsafe { view_cell(argument_cells.add(argument_index as usize)) },
        // None of these functions takes a random number.
        &mut RandomSource::create_from_seed(0),
    );
    let Some(GivenNumber::NumberDigits(NumberValue::IntegerNumber(shown_number), base_number)) =
        quick_number
    else {
        return None;
    };
    let shown_number = shown_number as u64;
    // Safety: as this function's contract.
    unsafe {
        match base_number {
            2 => write_shifted_text::<1>(shown_number, target_cell),
            8 => write_shifted_text::<3>(shown_number, target_cell),
            16 => write_shifted_text::<4>(shown_number, target_cell),
            _ => None,
        }
    }
}

/// [`give_shifted_digits`] of a number whose digits have `BASE_SHIFT` bits
/// each: with that known, no step is a division.
///
/// # Safety
/// As [`nphp_call_write_hex`]'s.
#[inline(always)]
unsafe fn write_shifted_text<const BASE_SHIFT: u32>(
    shown_number: u64,
    target_cell: *mut ValueCell,
) -> Option<NumberPair> {
    let digit_count = count_shifted_digits::<BASE_SHIFT>(shown_number);
    let mut text_block = core::ptr::null_mut();
    // Safety: the target is the call's own cell, and a cell with that tag
    // holds a live block; no value of the call is in a block used once
    // that is the target's too, as a value has its own cell.
    unsafe {
        if !target_cell.is_null() && read_tag(target_cell) == TEXT_TAG {
            text_block = text_heap::reuse_text(
                find_heap_state(),
                (*target_cell).cell_payload as *mut TextBlock,
                digit_count as u64,
            );
            if !text_block.is_null() {
                // The block is the new value's now, not let go of.
                (*target_cell).cell_tag = u64::from(UNSET_TAG);
            }
        }
        if text_block.is_null() {
            text_block = text_heap::allocate_text(find_heap_state(), digit_count as u64);
        }
    }
    if text_block.is_null() {
        // The usual way gives the error.
        return None;
    }
    // Whole groups: a block's room after its header is so many times 8
    // bytes.
    const _: () = assert!(text_heap::TEXT_HEADER_SIZE.is_multiple_of(8));
    // Safety: a block with room for the digits, used by nothing else.
    let text_bytes = unsafe { text_heap::find_text_bytes(text_block) };
    for group_index in 0..digit_count.div_ceil(DIGIT_GROUP_SIZE) {
        let digit_group = make_digit_group::<BASE_SHIFT>(shown_number, digit_count, group_index);
        // Safety: as above.
        unsafe {
            text_bytes
                .add(group_index * DIGIT_GROUP_SIZE)
                .cast::<[u8; DIGIT_GROUP_SIZE]>()
                .write_unaligned(digit_group);
        }
    }
    Some(give_pair(text_block as u64, TEXT_TAG))
}
