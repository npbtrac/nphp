//! The call of any of PHP's functions that print a value or format one
//! (`src/text_functions.rs`) with the values in cells, which gives a
//! value's payload and its tag: for the piece of the runtime for them
//! (`texts_runtime.rs`), and for the one for `eval`, which has them too.

use crate::array_items::ItemValue;
use crate::error_handlers::LATE_OUTPUT_FLAG;
use crate::native_layout::{DATA_ADDRESS, FAILED_CALL_TAG, OUTPUT_LINK_FIELD, PENDING_ADDRESS};
use crate::number_cells::{NumberPair, give_pair};
use crate::own_arguments::OwnCall;
use crate::php_messages::NoticeList;
use crate::text_functions::{CallOutlet, call_text_function, convert_shown_text, count_shown_values, read_shown_value};
use crate::value_cells::{
    append_frame_views, find_call_kind, keep_message_bytes, keep_notices, write_stop,
};
use crate::value_rules::{FunctionFailure, ValueBuffer, ValueView, find_own_name, is_unshown_call};

/// The program's output and the messages that wait for its code to print
/// them: what is printed meanwhile waits behind them.
struct ProgramOutlet;

impl CallOutlet for ProgramOutlet {
    fn give_notices(&mut self, notice_list: &NoticeList) {
        keep_notices(notice_list);
    }

    fn print_bytes(&mut self, printed_bytes: &[u8]) {
        // Safety: the field is in the program's memory.
        if unsafe { *(PENDING_ADDRESS as *const u64) } != 0 {
            return keep_message_bytes(LATE_OUTPUT_FLAG, printed_bytes);
        }
        print_output(printed_bytes);
    }
}

/// Calls the function and gives its value, with one use of what is in
/// memory: PHP's warnings wait for the compiled code to print them. An
/// error gives the length of its message, which has the call's frame, and
/// [`FAILED_CALL_TAG`].
#[inline(never)]
pub(crate) fn call_text_cells<'cell>(
    text_call: OwnCall,
    read_argument: &dyn Fn(u32) -> ValueView<'cell>,
) -> NumberPair {
    match call_text_function(text_call, read_argument, &mut ProgramOutlet) {
        Ok(given_item) => give_item(given_item),
        Err(function_failure) => {
            let message_length = write_text_failure(text_call, function_failure, read_argument);
            give_pair(message_length, FAILED_CALL_TAG)
        }
    }
}

/// A value's payload and its tag, for the compiled code.
#[inline(always)]
pub(crate) fn give_item(given_item: ItemValue) -> NumberPair {
    let given_cell = given_item.into_cell();
    give_pair(given_cell.cell_payload, given_cell.cell_tag as u8)
}

/// Prints bytes with the program's own routine.
pub(crate) fn print_output(printed_bytes: &[u8]) {
    // Safety: the field is in the program's data: 0, or the address of its
    // routine that prints, which is a C function taking bytes and a length
    // that copies them before it returns.
    unsafe {
        let output_link = *((DATA_ADDRESS + u64::from(OUTPUT_LINK_FIELD)) as *const u64);
        if output_link != 0 && !printed_bytes.is_empty() {
            let print_bytes: unsafe extern "C" fn(*const u8, u64) = core::mem::transmute(output_link);
            print_bytes(printed_bytes.as_ptr(), printed_bytes.len() as u64);
        }
    }
}

/// An error's message, with the frame of the call that gives it when PHP
/// shows one; its length.
#[cold]
#[inline(never)]
fn write_text_failure<'cell>(
    text_call: OwnCall,
    function_failure: FunctionFailure<'static>,
    read_argument: &dyn Fn(u32) -> ValueView<'cell>,
) -> u64 {
    let message_length = write_stop(
        find_call_kind(function_failure),
        |message_writer| function_failure.write_message(message_writer),
    );
    if is_unshown_call(text_call.function_number) {
        return message_length;
    }
    // Only the first ones are shown converted.
    let mut value_buffers = [ValueBuffer::default(); 5];
    let mut buffer_items = value_buffers.iter_mut();
    let views = (0..count_shown_values(text_call, read_argument)).map(|argument_index| {
        let value_view = read_shown_value(text_call, argument_index, read_argument);
        buffer_items
            .next()
            .and_then(|value_buffer| {
                convert_shown_text(
                    (text_call.function_number, text_call.argument_count),
                    &function_failure,
                    argument_index,
                    (value_view, value_buffer),
                )
            })
            .unwrap_or(value_view)
    });
    append_frame_views(
        message_length,
        find_own_name(text_call.function_number).unwrap_or("?"),
        views,
    )
}

/// What `use_source` makes of the program's own random numbers, those its
/// compiled code takes too, for a script that gave no seed.
pub fn use_random<Made>(
    use_source: impl FnOnce(&mut crate::random_source::RandomSource) -> Made,
) -> Made {
    let random_state = crate::native_layout::DATA_ADDRESS as *mut u64;
    // Safety: the first field of the program's memory.
    let mut random_source =
        crate::random_source::RandomSource::create_from_seed(unsafe { *random_state });
    let made_value = use_source(&mut random_source);
    // Safety: as above.
    unsafe { *random_state = random_source.find_state() };
    made_value
}
