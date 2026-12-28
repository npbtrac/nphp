//! The call of any of PHP's functions on arrays (`src/array_functions.rs`)
//! with the values in cells, which gives a value's payload and its tag: for
//! the piece of the runtime for them (`arrays_runtime.rs`), and for the one
//! for `eval`, which has those functions too.

use crate::array_items::ItemValue;
#[cfg(nphp_takes_spares)]
use crate::array_builders::{LISTED_NAME_FAILURE, change_array, settle_listed};
use crate::array_functions::{ArrayCall, GivenItem, call_array_function, convert_shown_number};
use crate::native_layout::{DATA_ADDRESS, FAILED_CALL_TAG};
#[cfg(nphp_takes_spares)]
use crate::native_layout::UNSET_TAG;
use crate::number_cells::{NumberPair, give_pair};
use crate::random_source::RandomSource;
use crate::value_cells::{append_frame_views, find_call_kind, keep_notices, write_stop};
use crate::value_rules::{FunctionFailure, find_own_name, is_unshown_call};
#[cfg(nphp_takes_spares)]
use crate::{value_cells::ValueCell, value_rules::find_given_name};

/// Calls the function and gives its value, with one use of what is in
/// memory: PHP's warnings wait for the compiled code to print them. An
/// error gives the length of its message, which has the call's frame, and
/// [`FAILED_CALL_TAG`].
///
/// # Safety
/// `read_item` gives the values of the call's cells, which live until
/// it is done.
#[inline(never)]
pub(crate) unsafe fn call_with_cells<'cell>(
    array_call: ArrayCall,
    read_item: &dyn Fn(u32) -> &'cell ItemValue,
) -> NumberPair {
    // The numbers with no seed are of the row the compiled code's are.
    let random_state = DATA_ADDRESS as *mut u64;
    // Safety: the first field of the program's memory.
    let mut random_source = RandomSource::create_from_seed(unsafe { *random_state });
    let given_result = call_array_function(
        array_call,
        &|argument_index| read_item(argument_index).view_value(),
        &|argument_index| Some(read_item(argument_index).see_through().clone()),
        &mut random_source,
        &mut |notice_list| keep_notices(notice_list),
    );
    // Safety: as above.
    unsafe { *random_state = random_source.find_state() };
    give_array_result(array_call, given_result, read_item)
}

/// What a call gives, as [`call_with_cells`] says.
#[inline(always)]
fn give_array_result<'cell>(
    array_call: ArrayCall,
    given_result: GivenItem,
    read_item: &dyn Fn(u32) -> &'cell ItemValue,
) -> NumberPair {
    match given_result {
        Ok(given_item) => {
            let given_cell = given_item.into_cell();
            give_pair(given_cell.cell_payload, given_cell.cell_tag as u8)
        }
        Err(function_failure) => {
            let message_length = write_call_failure(array_call, function_failure, read_item);
            give_pair(message_length, FAILED_CALL_TAG)
        }
    }
}

/// A call of a function that changes the array in `changed_cell`, or behind
/// the reference there, with the values after it in cells one after the
/// other; or in one array (`is_spread`). They are let go of.
///
/// # Safety
/// The cells are the program's: that of the array, which may have no
/// value, and `argument_count` others.
#[cfg(nphp_takes_spares)]
pub(crate) unsafe fn change_with_cells(
    (function_number, is_strict): (i64, bool),
    changed_cell: *mut ValueCell,
    (argument_cells, argument_count): (*mut ValueCell, u32),
    (is_spread, wants_result): (bool, bool),
) -> NumberPair {
    // Safety: the caller's promise; a cell is an item's.
    let changed_item = unsafe {
        if crate::value_cells::read_tag(changed_cell) == UNSET_TAG {
            // PHP's: a variable given by reference has a value.
            *changed_cell = ItemValue::NULL_VALUE.into_cell();
        }
        &mut *(changed_cell as *mut ItemValue)
    };
    // Safety: as above.
    let argument_items = unsafe {
        core::slice::from_raw_parts_mut(argument_cells as *mut ItemValue, argument_count as usize)
    };
    if is_spread
        && let Some(listed_array) = argument_items[0].find_array_mut()
        && settle_listed(listed_array).is_none()
    {
        return give_pair(
            crate::value_cells::write_failure(crate::script_memory::find_text_failure()),
            FAILED_CALL_TAG,
        );
    }
    let listed_view = match argument_items {
        [listed_item] if is_spread => match listed_item.view_value() {
            crate::value_rules::ValueView::ArrayItems(listed_view) => Some(listed_view),
            _ => None,
        },
        _ => None,
    };
    let array_call = ArrayCall {
        function_number,
        argument_count: 1 + listed_view.map_or(argument_count, |listed_view| {
            listed_view.count_elements() as u32
        }),
        is_strict,
    };
    let later_items = match listed_view {
        Some(listed_view) if !listed_view.is_list() => {
            let function_failure = LISTED_NAME_FAILURE;
            let message_length = write_stop(find_call_kind(function_failure), |message_writer| {
                function_failure.write_message(message_writer)
            });
            return give_pair(message_length, FAILED_CALL_TAG);
        }
        Some(listed_view) => listed_view.read_place_items(),
        None => &*argument_items,
    };
    let type_name = find_given_name(changed_item.see_through().view_value());
    let given_result = change_array(
        array_call,
        changed_item.see_through_mut().find_array_mut().ok_or(type_name),
        &|argument_index| later_items[argument_index as usize - 1].view_value(),
        &|argument_index| {
            Some(later_items[argument_index as usize - 1].see_through().clone())
        },
        wants_result,
        &mut |notice_list| keep_notices(notice_list),
    );
    let changed_item = &*changed_item;
    let given_pair = give_array_result(array_call, given_result, &|argument_index| {
        if argument_index == 0 {
            changed_item
        } else {
            &later_items[argument_index as usize - 1]
        }
    });
    if given_pair.second_number != u64::from(FAILED_CALL_TAG) {
        for argument_item in argument_items {
            // Safety: the cell has no value after this, and nothing of the
            // value it had is used again.
            unsafe {
                let argument_cell = argument_item.find_cell_mut();
                let unset_cell = ValueCell {
                    cell_payload: 0,
                    cell_tag: u64::from(UNSET_TAG),
                };
                drop(ItemValue::take_cell(argument_cell.replace(unset_cell)));
            }
        }
    }
    given_pair
}

/// An error's message, with the frame of the call that gives it when PHP
/// shows one; its length.
#[cold]
#[inline(never)]
fn write_call_failure<'cell>(
    array_call: ArrayCall,
    function_failure: FunctionFailure<'static>,
    read_item: &dyn Fn(u32) -> &'cell ItemValue,
) -> u64 {
    let message_length = write_stop(
        find_call_kind(function_failure),
        |message_writer| function_failure.write_message(message_writer),
    );
    if is_unshown_call(array_call.function_number) {
        return message_length;
    }
    append_frame_views(
        message_length,
        find_own_name(array_call.function_number).unwrap_or("?"),
        (0..array_call.argument_count).map(|argument_index| {
            let value_view = read_item(argument_index).view_value();
            convert_shown_number(
                array_call.function_number,
                &function_failure,
                argument_index,
                value_view,
            )
            .unwrap_or(value_view)
        }),
    )
}
