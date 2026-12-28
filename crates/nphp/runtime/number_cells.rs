//! What a function on numbers gives, as a value's payload and its tag, and
//! the call of any of them with the values in cells: for the piece of the
//! runtime for them (`numbers_runtime.rs`), and for the one for `eval`,
//! which has those functions too.

use crate::native_layout::{
    CALL_RULE_ADDRESS, DATA_ADDRESS, FAILED_CALL_TAG, FALSE_TAG, FLOAT_TAG, INTEGER_TAG, NULL_TAG,
    TEXT_TAG, UNSET_TAG,
};
use crate::array_items::ItemValue;
use crate::array_paths;
use crate::number_functions::{
    GivenNumber, NumberCall, call_number_function, convert_shown_value, write_digits,
};
use crate::php_messages::NoticeList;
use crate::random_source::RandomSource;
use crate::text_heap::{self, TextBlock};
use crate::value_cells::{
    ValueCell, append_frame_views, copy_cell, find_heap_state, find_stop_kind, keep_notices,
    read_tag, view_cell, write_failure, write_stop,
};
use crate::value_rules::{FunctionFailure, NumberValue, ValueBuffer, ValueView, find_own_name, format_value};
use crate::value_types::CallRule;
use crate::{script_memory, seeded_source};

/// Two numbers given back at once, in rax and rdx.
#[repr(C)]
pub struct NumberPair {
    pub(crate) first_number: u64,
    pub(crate) second_number: u64,
}

/// What a function gave ([`GivenNumber`]), for the compiled code.
///
/// # Safety
/// `argument_cells` are the call's.
#[inline(always)]
pub(crate) unsafe fn give_quickly(given_number: GivenNumber, argument_cells: *const ValueCell) -> NumberPair {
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
        GivenNumber::ArgumentArray(argument_index) => {
            // Safety: one of the call's cells; its value has one use more.
            let source_item = unsafe {
                ItemValue::copy_from(argument_cells.wrapping_add(argument_index as usize))
            };
            let array_item = match source_item.take_array() {
                Ok(array_value) => Some(array_value),
                Err(other_item) => array_paths::cast_to_array(other_item),
            };
            match array_item {
                Some(array_value) => {
                    let array_item = ItemValue::create_array(array_value);
                    // Safety: the item's own cell; it is not let go of.
                    unsafe { give_shared(array_item.find_cell()) }
                }
                None => {
                    let message_length = write_failure(script_memory::find_text_failure());
                    give_pair(message_length, FAILED_CALL_TAG)
                }
            }
        }
        GivenNumber::NamedText(named_text) => give_text_bytes(named_text.as_bytes()),
        GivenNumber::NumberText(number_value) => {
            let mut value_buffer = ValueBuffer::default();
            give_text_bytes(format_value(
                number_value.into(),
                &mut value_buffer,
                &NoticeList::default(),
            ))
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
pub(crate) fn give_text(text_length: u64, write_text: impl FnOnce(&mut [u8]) -> bool) -> NumberPair {
    let text_block = create_text_block(text_length, write_text);
    if text_block.is_null() {
        let message_length = write_failure(script_memory::find_text_failure());
        return give_pair(message_length, FAILED_CALL_TAG);
    }
    give_pair(text_block as u64, TEXT_TAG)
}

/// [`give_text`] of bytes that are there.
#[inline(never)]
fn give_text_bytes(given_bytes: &[u8]) -> NumberPair {
    give_text(given_bytes.len() as u64, |text_bytes| {
        text_bytes.copy_from_slice(given_bytes);
        true
    })
}

#[inline(always)]
pub(crate) fn give_number(number_value: NumberValue) -> NumberPair {
    match number_value {
        NumberValue::IntegerNumber(integer_value) => give_pair(integer_value as u64, INTEGER_TAG),
        NumberValue::FloatNumber(float_value) => give_pair(float_value.to_bits(), FLOAT_TAG),
    }
}

#[inline(always)]
pub(crate) fn give_pair(cell_payload: u64, cell_tag: u8) -> NumberPair {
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
pub(crate) unsafe fn call_number(number_call: NumberCall, argument_cells: *const ValueCell) -> NumberPair {
    let number_call = NumberCall {
        // The call's file kept whether it has `strict_types`.
        // Safety: the field is in the program's memory.
        is_strict: unsafe { *(CALL_RULE_ADDRESS as *const u64) } == CallRule::StrictCode as u64,
        ..number_call
    };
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
    let shown_value = convert_shown_value(
        number_call.function_number,
        &function_failure,
        |argument_index| read_argument(argument_index),
        &mut value_buffer,
    );
    append_frame_views(
        message_length,
        find_own_name(number_call.function_number).unwrap_or("?"),
        (0..number_call.argument_count).map(|argument_index| match shown_value {
            Some((shown_index, shown_view)) if argument_index == shown_index => shown_view,
            _ => read_argument(argument_index),
        }),
    )
}

/// A new string of `text_length` bytes, which `write_text` writes; null
/// when there is no memory, or nothing to write.
#[inline(always)]
pub(crate) fn create_text_block(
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
