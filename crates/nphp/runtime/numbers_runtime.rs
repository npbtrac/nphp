//! The runtime's piece for PHP's functions on numbers (epic 20, story 6):
//! `src/number_functions.rs`, built with no standard library, which
//! `build.rs` compiles and links at
//! [`native_layout::NUMBERS_RUNTIME_ADDRESS`]. Only a program whose script
//! can call one of them carries it: one the script names, or a function
//! whose name is known only when the script runs.
//!
//! The compiled code calls the functions scripts use most through entries
//! of their own, and the others through [`nphp_call_number`]. The piece
//! for names calls that one too: the program puts its address in `NUMBER_CALL_FIELD` when it starts.

#![no_std]

#[path = "../src/native_layout.rs"]
#[allow(dead_code)]
mod native_layout;
#[path = "text_heap.rs"]
#[allow(dead_code)]
mod text_heap;
#[path = "../src/value_rules.rs"]
#[allow(dead_code)]
mod value_rules;
#[path = "../src/float_functions.rs"]
mod float_functions;
#[path = "../src/number_functions.rs"]
mod number_functions;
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
#[path = "program_settings.rs"]
#[allow(dead_code)]
mod program_settings;
#[path = "site_places.rs"]
#[allow(dead_code)]
mod site_places;
#[path = "error_handlers.rs"]
#[allow(dead_code)]
mod error_handlers;
#[path = "../src/array_blocks.rs"]
#[allow(dead_code)]
mod array_blocks;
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
#[path = "runtime_support.rs"]
mod runtime_support;

use native_layout::{
    DATA_ADDRESS, FAILED_CALL_TAG, FALSE_TAG, FLOAT_TAG, INTEGER_TAG, NULL_TAG, TEXT_TAG, UNSET_TAG,
};
use number_functions::{
    DIGIT_GROUP_SIZE, GivenNumber, NumberCall, count_shifted_digits, make_digit_group, call_number_function, call_quick_function, takes_random_number,
    convert_shown_value, write_digits,
};
use php_messages::NoticeList;
use random_source::{RandomSource, measure_range};
use text_heap::TextBlock;
use value_cells::{
    ValueCell, append_frame_views, copy_cell, find_heap_state, find_stop_kind, keep_notices, read_tag,
    view_cell, write_failure, write_stop,
};
use value_rules::{FunctionFailure, NumberValue, ValueBuffer, ValueView, find_own_name};

/// Two numbers given back at once, in rax and rdx.
#[repr(C)]
pub struct NumberPair {
    first_number: u64,
    second_number: u64,
}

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
    let number_call = NumberCall {
        function_number,
        argument_count: argument_count as u32,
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
    const _: () = assert!(
        text_heap::SMALLEST_CLASS_SIZE % 8 == 0 && text_heap::TEXT_HEADER_SIZE % 8 == 0
    );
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

/// What a function gave ([`GivenNumber`]), for the compiled code.
///
/// # Safety
/// `argument_cells` are the call's.
#[inline(always)]
unsafe fn give_quickly(given_number: GivenNumber, argument_cells: *const ValueCell) -> NumberPair {
    match given_number {
        GivenNumber::NullValue => give_pair(0, NULL_TAG),
        GivenNumber::BooleanValue(boolean_value) => {
            give_pair(0, FALSE_TAG + u8::from(boolean_value))
        }
        GivenNumber::NumberValue(number_value) => give_number(number_value),
        GivenNumber::ArgumentValue(argument_index) => {
            // Safety: one of the call's cells.
            unsafe { give_shared(argument_cells.wrapping_add(argument_index as usize)) }
        }
        GivenNumber::ElementValue(place_index) => {
            // Safety: the call's first cell, an array's.
            let ValueView::ArrayItems(array_view) = (unsafe { view_cell(argument_cells) }) else {
                unreachable!("an element is an array's");
            };
            match array_view.find_place_value(place_index as usize) {
                // Safety: a value's cell, in an array that lives.
                Some(item_value) => unsafe { give_shared(item_value.find_cell()) },
                None => give_pair(0, NULL_TAG),
            }
        }
        GivenNumber::NumberDigits(digit_number, base_number) => {
            write_digits(digit_number, base_number, |digit_bytes| {
                give_text(digit_bytes.len() as u64, |text_bytes| {
                    text_bytes.copy_from_slice(digit_bytes);
                    true
                })
            })
        }
        GivenNumber::SecureBytes(byte_count) => {
            give_text(byte_count, seeded_source::fill_secure_bytes)
        }
    }
}

/// A cell's value, which has one use more from now on.
///
/// # Safety
/// The cell has a value, which lives.
#[inline(always)]
unsafe fn give_shared(given_cell: *const ValueCell) -> NumberPair {
    let cell_tag = read_tag(given_cell);
    // Safety: the caller's promise.
    unsafe {
        if cell_tag >= TEXT_TAG {
            let mut shared_cell = ValueCell {
                cell_payload: 0,
                cell_tag: u64::from(UNSET_TAG),
            };
            copy_cell(&mut shared_cell, given_cell);
        }
        give_pair((*given_cell).cell_payload, cell_tag)
    }
}

/// A new string of `text_length` bytes, which `write_text` writes, or the
/// error of having no memory for it.
#[inline(always)]
fn give_text(text_length: u64, write_text: impl FnOnce(&mut [u8]) -> bool) -> NumberPair {
    let text_block = create_text_block(text_length, write_text);
    if text_block.is_null() {
        let message_length = write_failure(script_memory::find_text_failure());
        return give_pair(message_length, FAILED_CALL_TAG);
    }
    give_pair(text_block as u64, TEXT_TAG)
}

#[inline(always)]
fn give_number(number_value: NumberValue) -> NumberPair {
    match number_value {
        NumberValue::IntegerNumber(integer_value) => give_pair(integer_value as u64, INTEGER_TAG),
        NumberValue::FloatNumber(float_value) => give_pair(float_value.to_bits(), FLOAT_TAG),
    }
}

#[inline(always)]
fn give_pair(cell_payload: u64, cell_tag: u8) -> NumberPair {
    NumberPair {
        first_number: cell_payload,
        second_number: u64::from(cell_tag),
    }
}

/// The call of any number function: PHP's warnings wait for the compiled
/// code to print them, and an error's message has the call's frame.
///
/// # Safety
/// As [`nphp_call_number`]'s.
#[inline(never)]
unsafe fn call_number(number_call: NumberCall, argument_cells: *const ValueCell) -> NumberPair {
    let read_argument = |argument_index: u32| {
        // Safety: a function reads only the values it got.
        unsafe { view_cell(argument_cells.add(argument_index as usize)) }
    };
    let notice_list = NoticeList::default();
    // The numbers with no seed are of the row the compiled code's are.
    let random_state = DATA_ADDRESS as *mut u64;
    // Safety: the first field of the program's memory.
    let mut random_source = RandomSource::create_from_seed(unsafe { *random_state });
    let given_result =
        call_number_function(number_call, read_argument, &mut random_source, &notice_list);
    // Safety: as above.
    unsafe { *random_state = random_source.find_state() };
    keep_notices(&notice_list);
    match given_result {
        // Safety: as this function's contract.
        Ok(given_number) => unsafe { give_quickly(given_number, argument_cells) },
        Err(function_failure) => {
            let message_length = write_call_failure(number_call, function_failure, read_argument);
            give_pair(message_length, FAILED_CALL_TAG)
        }
    }
}

/// An error's message, with the frame of the call that gives it; its
/// length.
#[cold]
#[inline(never)]
fn write_call_failure<'cell>(
    number_call: NumberCall,
    function_failure: FunctionFailure<'static>,
    read_argument: impl Fn(u32) -> ValueView<'cell>,
) -> u64 {
    let message_length = write_stop(
        find_stop_kind(function_failure.find_thrown_class()),
        |message_writer| function_failure.write_message(message_writer),
    );
    let mut value_buffer = ValueBuffer::default();
    let shown_first = convert_shown_value(
        number_call.function_number,
        &function_failure,
        || read_argument(0),
        &mut value_buffer,
    );
    append_frame_views(
        message_length,
        find_own_name(number_call.function_number).unwrap_or("?"),
        (0..number_call.argument_count).map(|argument_index| match shown_first {
            Some(shown_view) if argument_index == 0 => shown_view,
            _ => read_argument(argument_index),
        }),
    )
}

/// A new string of `text_length` bytes, which `write_text` writes; null
/// when there is no memory, or nothing to write.
#[inline(always)]
fn create_text_block(
    text_length: u64,
    write_text: impl FnOnce(&mut [u8]) -> bool,
) -> *mut TextBlock {
    // Safety: the program's only heap state.
    let text_block = unsafe { text_heap::allocate_text(find_heap_state(), text_length) };
    if text_block.is_null() {
        return text_block;
    }
    // Safety: a new block of `text_length` bytes, used by nothing else.
    let is_written = write_text(unsafe {
        core::slice::from_raw_parts_mut(
            text_heap::find_text_bytes(text_block),
            text_length as usize,
        )
    });
    if !is_written {
        // Safety: the block's only use.
        unsafe { text_heap::release_text(find_heap_state(), text_block) };
        return core::ptr::null_mut();
    }
    text_block
}
