//! The call of any of PHP's functions on arrays (`src/array_functions.rs`)
//! with the values in cells, which gives a value's payload and its tag: for
//! the piece of the runtime for them (`arrays_runtime.rs`), and for the one
//! for `eval`, which has those functions too.

use crate::array_functions::{ArrayCall, call_array_function, convert_shown_number};
use crate::native_layout::{DATA_ADDRESS, FAILED_CALL_TAG};
use crate::number_cells::{NumberPair, give_pair};
use crate::random_source::RandomSource;
use crate::value_cells::{append_frame_views, find_stop_kind, keep_notices, write_stop};
use crate::value_rules::{FunctionFailure, ValueView, find_own_name, is_unshown_call};

/// Calls the function and gives its value, with one use of what is in
/// memory: PHP's warnings wait for the compiled code to print them. An
/// error gives the length of its message, which has the call's frame, and
/// [`FAILED_CALL_TAG`].
///
/// # Safety
/// `read_argument` gives the values of the call's cells, which live until
/// it is done.
#[inline(always)]
pub(crate) unsafe fn call_with_cells<'cell>(
    array_call: ArrayCall,
    read_argument: impl Fn(u32) -> ValueView<'cell>,
) -> NumberPair {
    // The numbers with no seed are of the row the compiled code's are.
    let random_state = DATA_ADDRESS as *mut u64;
    // Safety: the first field of the program's memory.
    let mut random_source = RandomSource::create_from_seed(unsafe { *random_state });
    let given_result = call_array_function(
        array_call,
        &read_argument,
        &mut random_source,
        &mut |notice_list| keep_notices(notice_list),
    );
    // Safety: as above.
    unsafe { *random_state = random_source.find_state() };
    match given_result {
        Ok(given_item) => {
            let given_cell = given_item.into_cell();
            give_pair(given_cell.cell_payload, given_cell.cell_tag as u8)
        }
        Err(function_failure) => {
            let message_length = write_call_failure(array_call, function_failure, read_argument);
            give_pair(message_length, FAILED_CALL_TAG)
        }
    }
}

/// An error's message, with the frame of the call that gives it when PHP
/// shows one; its length.
#[cold]
#[inline(never)]
fn write_call_failure<'cell>(
    array_call: ArrayCall,
    function_failure: FunctionFailure<'static>,
    read_argument: impl Fn(u32) -> ValueView<'cell>,
) -> u64 {
    let message_length = write_stop(
        find_stop_kind(function_failure.find_thrown_class()),
        |message_writer| function_failure.write_message(message_writer),
    );
    if is_unshown_call(array_call.function_number) {
        return message_length;
    }
    append_frame_views(
        message_length,
        find_own_name(array_call.function_number).unwrap_or("?"),
        (0..array_call.argument_count).map(|argument_index| {
            let value_view = read_argument(argument_index);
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
