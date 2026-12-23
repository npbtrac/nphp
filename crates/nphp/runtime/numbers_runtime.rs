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
#[path = "value_cells.rs"]
#[allow(dead_code)]
mod value_cells;
#[path = "runtime_support.rs"]
mod runtime_support;

use native_layout::{
    DATA_ADDRESS, FAILED_CALL_TAG, FALSE_TAG, FLOAT_TAG, INTEGER_TAG, NULL_TAG, TEXT_TAG,
};
use number_functions::{
    GivenNumber, NumberCall, call_number_function, call_quick_function, takes_random_number,
    convert_shown_value, write_digits,
};
use php_messages::NoticeList;
use random_source::{RandomSource, measure_range, pick_seeded};
use text_heap::TextBlock;
use value_cells::{
    ValueCell, append_frame_views, find_heap_state, find_stop_kind, keep_notices, read_tag,
    view_cell, write_failure, write_stop,
};
use value_rules::{
    ABSOLUTE_FUNCTION, DIVIDE_WHOLE_FUNCTION, FunctionFailure, GREATEST_PAIR_FUNCTION, LEAST_PAIR_FUNCTION,
    MERSENNE_RAND_FUNCTION, NumberValue, ROUND_DOWN_FUNCTION, ROUND_FUNCTION, ROUND_UP_FUNCTION,
    SQUARE_ROOT_FUNCTION, ValueBuffer, ValueView, find_own_name,
};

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
    pick_seeded(low_value, measure_range(low_value, high_value))
}

/// `abs(...)`.
///
/// # Safety
/// As [`nphp_call_number`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_absolute(
    argument_cells: *const ValueCell,
    argument_count: u64,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe { call_known_number(ABSOLUTE_FUNCTION, argument_cells, argument_count) }
}

/// `floor(...)`.
///
/// # Safety
/// As [`nphp_call_number`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_round_down(
    argument_cells: *const ValueCell,
    argument_count: u64,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe { call_known_number(ROUND_DOWN_FUNCTION, argument_cells, argument_count) }
}

/// `ceil(...)`.
///
/// # Safety
/// As [`nphp_call_number`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_round_up(
    argument_cells: *const ValueCell,
    argument_count: u64,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe { call_known_number(ROUND_UP_FUNCTION, argument_cells, argument_count) }
}

/// `sqrt(...)`.
///
/// # Safety
/// As [`nphp_call_number`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_square_root(
    argument_cells: *const ValueCell,
    argument_count: u64,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe { call_known_number(SQUARE_ROOT_FUNCTION, argument_cells, argument_count) }
}

/// `round(...)`.
///
/// # Safety
/// As [`nphp_call_number`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_round(
    argument_cells: *const ValueCell,
    argument_count: u64,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe { call_known_number(ROUND_FUNCTION, argument_cells, argument_count) }
}

/// `intdiv(...)`.
///
/// # Safety
/// As [`nphp_call_number`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_divide_whole(
    argument_cells: *const ValueCell,
    argument_count: u64,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe { call_known_number(DIVIDE_WHOLE_FUNCTION, argument_cells, argument_count) }
}

/// `min(...)` of two values.
///
/// # Safety
/// As [`nphp_call_number`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_least(
    argument_cells: *const ValueCell,
    argument_count: u64,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe { call_known_number(LEAST_PAIR_FUNCTION, argument_cells, argument_count) }
}

/// `max(...)` of two values.
///
/// # Safety
/// As [`nphp_call_number`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_greatest(
    argument_cells: *const ValueCell,
    argument_count: u64,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe { call_known_number(GREATEST_PAIR_FUNCTION, argument_cells, argument_count) }
}

/// `mt_rand(...)`.
///
/// # Safety
/// As [`nphp_call_number`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_mersenne_rand(
    argument_cells: *const ValueCell,
    argument_count: u64,
) -> NumberPair {
    // Safety: as this function's contract.
    unsafe { call_known_number(MERSENNE_RAND_FUNCTION, argument_cells, argument_count) }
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
            let given_cell = argument_cells.wrapping_add(argument_index as usize);
            let cell_tag = read_tag(given_cell);
            // Safety: one of the call's cells; a string's is a live block,
            // which has one use more from now on.
            unsafe {
                let cell_payload = (*given_cell).cell_payload;
                if cell_tag == TEXT_TAG {
                    text_heap::retain_text(cell_payload as *mut TextBlock);
                }
                give_pair(cell_payload, cell_tag)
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
