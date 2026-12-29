//! PHP's warnings, notices and deprecations, and its errors that end the
//! script, in a compiled program (epic 16, story 2): part of the runtime
//! every program carries.
//!
//! The runtime keeps the warnings an operation gives
//! ([`crate::value_cells::keep_message`]); after each routine the code
//! checks whether any wait, and calls [`nphp_print_notices`] with the
//! record of its place. An error that ends the script goes to
//! [`nphp_report_stop`], which prints PHP's report with its stack trace:
//! the calls are found by walking the frames (`rbp`), whose return
//! addresses the program's table of call places names; the includes
//! that run are records the code keeps on the stack.
//!
//! The records nphp writes in the program's constant data are those of
//! `runtime/call_places.rs`.

use crate::error_handlers::{
    DECLINED_LEVEL_FLAG, HANDLER_ANSWER_MASK, HANDLER_FAILED, HANDLER_NONE, HANDLER_TAKEN, LATE_VALUE_FLAG, find_handler_state,
};
use crate::native_layout::{
    DATA_ADDRESS, ERROR_LEVEL_ADDRESS, EVAL_GUARD_ADDRESS, EXIT_STATUS_ADDRESS, INCLUDE_TOP_FIELD,
    GIVEN_COUNT_SLOT, MESSAGE_ADDRESS, 
    OUTPUT_LINK_FIELD, PENDING_ADDRESS, SHOW_RULE_ADDRESS, 
    STACK_TOP_FIELD, UNSET_TAG,
};
use crate::call_places::{
    CALL_KIND, ENTRANCE_KIND, EVAL_KIND, EvalGuard, FOUND_KIND, FoundRecord, HANDLER_KIND, INLINE_HEADER_SIZE, NAMED_KIND, PATH_END, PATH_START,
    ReportPart, find_call_place, read_place,
};
use crate::named_calls::{NamedState, write_user_call};
use crate::php_messages::{
    E_ALL, E_ERROR, E_USER_ERROR, ReportHead, ShowRule, ThrownClass, find_level_label,
};
use crate::site_places::visit_site_path;
use crate::text_heap::{self, TextBlock, find_text_bytes};
use crate::value_cells::{
    BEGUN_REPORT_KIND, EXIT_KIND, FATAL_KIND, FEW_ARGUMENTS_KIND, OWN_LIMIT_KIND, PLACE_FRAME_MARK, STOP_PLACE_MARK, USER_CALL_MARK, ValueCell,
    read_begun_report, read_tag, release_uncounted, release_value, view_cell, write_failure, write_stop,
};
use crate::value_rules::{CallFailure, OperationFailure, ValueView, check_exhausted_message};
use core::fmt::Write;

/// The flag of [`nphp_report_stop`] for a message nphp wrote when it
/// compiled, which may hold paths below the root.
pub const MARKED_MESSAGE: u64 = 1;
/// The flag of an error PHP finds when it compiles a file: the include
/// that reads the file is not a frame of its stack trace yet.
pub const COMPILE_ERROR_MESSAGE: u64 = 2;

/// Prints the warnings that wait, at the place `place_record` in the
/// frame `frame_pointer`: each goes to the error handler first, when one
/// is set for its level; those it doesn't take are printed when
/// `error_reporting` reports them. Gives 0, or the length of the message
/// of an error that ends the script there (from the handler's call, or
/// `E_USER_ERROR` the handler didn't take).
///
/// # Safety
/// `place_record` is a record of a place nphp wrote; `frame_pointer` the
/// frame of the code at that place.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_print_notices(place_record: *const u8, frame_pointer: u64) -> u64 {
    let mut output_writer = OutputWriter::create_output();
    // Safety: the caller passes a place record nphp wrote (or null) and the
    // frame of the code at that place.
    let message_length = unsafe { write_notices(&mut output_writer, place_record, frame_pointer) };
    output_writer.flush_bytes();
    message_length
}

/// Runs the functions `register_shutdown_function` set, in order, those
/// they set too, each with no place (`[internal function]`). Gives 0, or
/// the length of the message of an error that ends them (the code
/// reports it with no place); once one ended so, none runs again.
///
/// # Safety
/// The program's state is as the code left it at the end of the script,
/// or after an error ended it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_run_shutdown_calls() -> u64 {
    // `exit` may have ended calls of code from `eval`: no error goes there
    // any more.
    // Safety: the field is in the program's data, mapped from the start.
    unsafe { *(EVAL_GUARD_ADDRESS as *mut u64) = 0 };
    let Some(handler_state) = find_handler_state() else {
        return 0;
    };
    // The calls that ran have ended, those of code from `eval` too.
    crate::script_memory::end_call_frames();
    // So have the includes: after an error, their records are on the
    // stack the functions for the end write over, and a stack trace
    // must not read them.
    // Safety: the field is in the program's data, mapped from the start.
    unsafe { *((DATA_ADDRESS + u64::from(INCLUDE_TOP_FIELD)) as *mut u64) = 0 };
    let mut is_start = 1;
    loop {
        // Safety: the routine is the one the piece that keeps the
        // handlers wrote, called with the flag it takes.
        let call_answer = unsafe { (handler_state.shutdown_routine)(is_start) };
        is_start = 0;
        if call_answer & HANDLER_ANSWER_MASK == HANDLER_FAILED {
            return call_answer >> 2;
        }
        if call_answer == 0 {
            return 0;
        }
        // The warnings of nphp's own function called so: no place.
        let mut output_writer = OutputWriter::create_output();
        // Safety: a null place is read as none, and the frame 0 is never
        // walked.
        let message_length = unsafe { write_notices(&mut output_writer, core::ptr::null(), 0) };
        output_writer.flush_bytes();
        if message_length != 0 {
            return message_length;
        }
    }
}

/// An error that ends the script, at `place_record`, in the frame at
/// `frame_pointer`: the message (`message_length` bytes) is its kind
/// (the class PHP throws, [`FATAL_KIND`] or [`OWN_LIMIT_KIND`]), its
/// text, then optionally a 0 byte and the frame of PHP's function that
/// failed (`rand('x', 1)`), then, for too few values
/// ([`FEW_ARGUMENTS_KIND`]) only, a 0 byte and the 8-byte address of the
/// place to name instead of `place_record`. The warnings
/// that wait are printed first, then PHP's report when `error_reporting`
/// reports fatal errors; gives 0. For one of nphp's own limits, gives 1:
/// the code then prints nphp's message ([`nphp_write_own_stop`]). When code
/// from `eval` called the function that failed, PHP's report goes to that
/// call ([`EvalGuard`]), and this gives 2: the code goes back there.
///
/// # Safety
/// The message is `message_length` bytes; `place_record` a record of a
/// place nphp wrote; `frame_pointer` the frame of the code that stopped.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_report_stop(
    message_bytes: *const u8,
    message_length: u64,
    place_record: *const u8,
    frame_pointer: u64,
    message_flags: u64,
) -> u64 {
    // Safety: the message is the one the runtime wrote at MESSAGE_ADDRESS, or
    // nphp in its constant data, and the code passes its own length with it.
    let message_bytes = unsafe { core::slice::from_raw_parts(message_bytes, message_length as usize) };
    let mut output_writer = OutputWriter::create_output();
    let Some((&stop_kind, message_rest)) = message_bytes.split_first() else {
        // Safety: as this function's contract.
        let _ = unsafe { write_notices(&mut output_writer, place_record, frame_pointer) };
        output_writer.flush_bytes();
        return 1;
    };
    if stop_kind == EXIT_KIND {
        // Read before the warnings, whose handler may write a message.
        let exit_call = read_exit_call(message_rest);
        // Safety: as this function's contract.
        let notice_length = unsafe { write_notices(&mut output_writer, place_record, frame_pointer) };
        if notice_length != 0 {
            // The warnings' handler ended the script first.
            output_writer.flush_bytes();
            // Safety: the message is the one the warnings left, whose
            // address is at MESSAGE_ADDRESS.
            return unsafe {
                nphp_report_stop(
                    *(MESSAGE_ADDRESS as *const u64) as *const u8,
                    notice_length,
                    place_record,
                    frame_pointer,
                    0,
                )
            };
        }
        if let Some((exit_status, exit_text)) = exit_call {
            if let Some(exit_status) = exit_status {
                write_exit_status(exit_status);
            }
            output_writer.write_bytes(exit_text);
        }
        output_writer.flush_bytes();
        return 0;
    }
    // An error ends the script here: none of the warnings can end it.
    // Safety: as this function's contract.
    let _ = unsafe { write_notices(&mut output_writer, place_record, frame_pointer) };
    write_exit_status(FAILURE_EXIT_STATUS);
    if stop_kind == OWN_LIMIT_KIND {
        output_writer.flush_bytes();
        return 1;
    }
    if read_error_level() & E_ERROR == 0 {
        output_writer.flush_bytes();
        return 0;
    }
    if stop_kind == BEGUN_REPORT_KIND {
        // Safety: as this function's contract; the bytes the message names
        // are the report code from `eval` wrote and never frees, and no text
        // of the script is part of such a message.
        return show_or_keep(&mut output_writer, &|output_writer, report_head| unsafe {
            write_begun_report(output_writer, report_head, message_rest, place_record, frame_pointer)
        });
    }
    let is_few_arguments = stop_kind == FEW_ARGUMENTS_KIND;
    // The text may hold 0 bytes from the script (a name called by name,
    // `trigger_error`'s message), so the parts are found from the end,
    // where nphp wrote them: only a message of too few values ends with
    // an address, never read from the bytes of any other message. Its
    // text and frame hold no 0 byte, so the address is there only when
    // both separators are (a write the heap had no memory for is left
    // out whole, and may have cut the message short).
    let few_parts = message_rest
        .split_last_chunk::<8>()
        .filter(|_| is_few_arguments)
        .and_then(|(head_bytes, &address_bytes)| {
            let head_bytes = head_bytes.strip_suffix(&[0])?;
            head_bytes.contains(&0).then_some((head_bytes, u64::from_le_bytes(address_bytes)))
        });
    let (message_head, error_record) = match few_parts {
        Some((head_bytes, 0)) => (head_bytes, place_record),
        Some((head_bytes, record_address)) => (head_bytes, record_address as *const u8),
        None => (message_rest, place_record),
    };
    // A frame never holds a 0 byte: its values are written escaped.
    let frame_start = message_head.iter().rposition(|&message_byte| message_byte == 0);
    let (message_text, frame_text) = match frame_start {
        Some(frame_offset) => message_head.split_at(frame_offset),
        None => (message_head, &b""[..]),
    };
    let frame_text = frame_text.get(1..).unwrap_or_default();
    let thrown_class = if is_few_arguments {
        Some(ThrownClass::ArgumentCountError)
    } else {
        (stop_kind < FATAL_KIND).then(|| ThrownClass::find_class_of(stop_kind))
    };
    // Safety: the record is the caller's place, or the record of a
    // declaration nphp_write_few_arguments wrote at the end of its own
    // message, found only for that kind.
    let (error_line, error_part, _) = unsafe { read_place(error_record) };
    // Thrown by nphp's own function called at the end: no file runs.
    let write_error_path = |output_writer: &mut OutputWriter| {
        if error_record.is_null() {
            output_writer.write_bytes(b"[no active file]");
        } else {
            write_site_path(output_writer, error_part);
        }
    };
    let write_report = |output_writer: &mut OutputWriter, report_head: ReportHead| {
        output_writer.write_fatal_head(report_head);
        if let Some(thrown_class) = thrown_class {
            let _ = write!(output_writer, "Uncaught {}: ", thrown_class.find_class_name());
        }
        if message_flags & MARKED_MESSAGE != 0 {
            write_marked_text(output_writer, message_text);
        } else if is_few_arguments {
            write_stop_place_text(output_writer, message_text, place_record);
        } else {
            write_named_text(output_writer, message_text);
        }
        let _ = output_writer.write_str(" in ");
        write_error_path(output_writer);
        if thrown_class.is_some() {
            let _ = writeln!(output_writer, ":{error_line}");
        } else {
            let _ = writeln!(output_writer, " on line {error_line}");
        }
        let _ = output_writer.write_str("Stack trace:\n");
        let mut frame_count = 0;
        // Safety: the caller passes a place record nphp wrote, or null.
        let (stop_line, stop_part, inline_record) = unsafe { read_place(place_record) };
        // An error of PHP's compiler, in a file an include reads: that
        // include is not a frame yet.
        let is_compile_error = message_flags & COMPILE_ERROR_MESSAGE != 0;
        // With no memory left, PHP shows only the call that ran.
        let frame_limit = if thrown_class.is_none() && check_exhausted_message(message_text) {
            1
        } else {
            u32::MAX
        };
        if !frame_text.is_empty() {
            let stop_place = (!place_record.is_null()).then_some((stop_part, stop_line));
            let mut frame_text = frame_text;
            // `call_user_func` with names made the call, or a function of an
            // extension: its frame too.
            while let Some(marked_text) = frame_text.strip_prefix(&[USER_CALL_MARK]) {
                let inner_length = marked_text
                    .iter()
                    .position(|&frame_byte| frame_byte == USER_CALL_MARK)
                    .unwrap_or(marked_text.len());
                write_frame_head(output_writer, frame_count, None);
                output_writer.write_bytes(&marked_text[..inner_length]);
                output_writer.write_bytes(b"\n");
                frame_count += 1;
                frame_text = marked_text.get(inner_length + 1..).unwrap_or_default();
            }
            write_frame_head(output_writer, frame_count, stop_place);
            write_named_text(output_writer, frame_text);
            output_writer.write_bytes(b"\n");
            frame_count += 1;
        }
        if !inline_record.is_null() && frame_count < frame_limit {
            // Safety: the record of the copied call comes from the place's
            // record, and its values are in the frame of the code at that
            // place.
            frame_count = unsafe {
            write_inline_frame(output_writer, (frame_count, frame_limit), inline_record, frame_pointer)
        };
        }
        // Safety: the walk reads only addresses it found on the script's
        // stack, and records the table of call places names.
        frame_count = unsafe {
            write_frames(output_writer, (frame_count, frame_limit), frame_pointer, is_compile_error)
        };
        output_writer.finish_frames(frame_count);
        if thrown_class.is_some() {
            let _ = output_writer.write_str("  thrown in ");
            write_error_path(output_writer);
            let _ = writeln!(output_writer, " on line {error_line}");
        }
    };
    show_or_keep(&mut output_writer, &write_report)
}

/// The report of an error that ends the script: shown, which gives 0, or
/// handed to the call of code from `eval` that runs, which gives 2
/// ([`nphp_report_stop`]).
#[inline(never)]
fn show_or_keep(
    output_writer: &mut OutputWriter,
    write_report: &dyn Fn(&mut OutputWriter, ReportHead),
) -> u64 {
    // Safety: the field is in the program's data: 0, or the address of what
    // the innermost call of code from `eval` keeps while it runs.
    let eval_guard = unsafe { (*(EVAL_GUARD_ADDRESS as *const *const EvalGuard)).as_ref() };
    let Some(eval_guard) = eval_guard else {
        show_report(output_writer, write_report);
        output_writer.flush_bytes();
        return 0;
    };
    output_writer.flush_bytes();
    let mut kept_writer = OutputWriter::create_kept(eval_guard);
    write_report(&mut kept_writer, ReportHead::Output);
    kept_writer.flush_bytes();
    let include_field = (DATA_ADDRESS + u64::from(INCLUDE_TOP_FIELD)) as *mut u64;
    // The includes that run in the call end with it: their records are on
    // the stack below it, each with the one before at 24 bytes.
    // Safety: the field is in the program's data; it and each record hold
    // the address of a record on the script's stack, or 0.
    unsafe {
        while *include_field != 0 && *include_field < eval_guard.stack_pointer {
            *include_field = *((*include_field + 24) as *const u64);
        }
    }
    2
}

/// The exit status of a script an error of PHP's ends.
const FAILURE_EXIT_STATUS: u8 = 255;

/// What the message of `exit` ([`EXIT_KIND`]) says after its kind: the
/// exit status, if it gives one, and the text to print.
fn read_exit_call(message_rest: &[u8]) -> Option<(Option<u8>, &'static [u8])> {
    let (&[has_status, exit_status], text_fields) = message_rest.split_first_chunk::<2>()?;
    let (address_bytes, length_bytes) = text_fields.split_first_chunk::<8>()?;
    let length_bytes = length_bytes.first_chunk::<8>()?;
    let text_address = u64::from_le_bytes(*address_bytes);
    let text_length = u64::from_le_bytes(*length_bytes);
    let exit_text = if text_length == 0 {
        &[][..]
    } else {
        // Safety: the runtime wrote the address and the length of a
        // string it keeps until the program ends.
        unsafe { core::slice::from_raw_parts(text_address as *const u8, text_length as usize) }
    };
    Some(((has_status != 0).then_some(exit_status), exit_text))
}

fn write_exit_status(exit_status: u8) {
    // Safety: the field is 8 bytes of the program's memory at a fixed
    // place.
    unsafe { *(EXIT_STATUS_ADDRESS as *mut u64) = u64::from(exit_status) };
}

/// Writes PHP's error for a `match` none of whose arms takes the value of
/// `subject_cell` (`null` for a variable with no value). Gives its
/// length.
///
/// # Safety
/// `subject_cell` is a cell of the program.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_write_unmatched(subject_cell: *const ValueCell) -> u64 {
    let subject_view = if crate::value_cells::read_tag(subject_cell) == UNSET_TAG {
        ValueView::NullValue
    } else {
        // Safety: the cell has a value.
        unsafe { view_cell(subject_cell) }
    };
    write_stop(ThrownClass::UnhandledMatchError as u8, |message_writer| {
        crate::php_messages::write_unmatched_message(subject_view, message_writer)
    })
}

/// Writes the message of calls of `function_name` (`name_length`
/// bytes, `parameter_count` parameters) that nest too deep or would take
/// the stack too low (`failure_number`, a [`CallFailure`]): PHP's fatal
/// error when the memory limit stops them first (epic 16, story 5),
/// nphp's own when not. Gives its length.
///
/// # Safety
/// `name_bytes` is the function's name, `name_length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_write_frames_stop(
    failure_number: u64,
    name_bytes: *const u8,
    name_length: u64,
    parameter_count: u64,
) -> u64 {
    // A script that passed its time limit stops at its next call (the
    // timer's signal moved the stack limit): PHP's error for the time.
    if let Some(limit_seconds) = crate::script_clock::take_time_out() {
        return crate::value_cells::write_failure(OperationFailure::TimeExceeded(limit_seconds));
    }
    // Never fails: the number is a constant nphp wrote in the stub from a
    // `CallFailure`, never a value of the script.
    let call_failure = CallFailure::find_failure(failure_number as u8).expect("nphp passes one");
    if let Some(operation_failure) = crate::script_memory::find_call_shortage(call_failure) {
        return crate::value_cells::write_failure(operation_failure);
    }
    // Safety: the stub passes a name in the program's constant data and its
    // length.
    let function_name = unsafe { core::slice::from_raw_parts(name_bytes, name_length as usize) };
    crate::value_cells::write_stop(crate::value_cells::OWN_LIMIT_KIND, |message_writer| {
        call_failure.write_message(function_name, (0, parameter_count as u32), None, message_writer)
    })
}

/// Writes PHP's fatal error for the time limit, for the head of a loop
/// that found the script passed it (epic 16, story 6): the message's
/// length, as [`nphp_write_frames_stop`] gives it.
#[unsafe(no_mangle)]
pub extern "C" fn nphp_write_time_stop() -> u64 {
    let limit_seconds = crate::script_clock::take_time_out().unwrap_or_default();
    crate::value_cells::write_failure(OperationFailure::TimeExceeded(limit_seconds))
}

/// Starts the time limit the program was compiled with (`max_execution_time`
/// above 0), in seconds, when it starts.
#[unsafe(no_mangle)]
pub extern "C" fn nphp_start_time_limit(limit_seconds: i64) {
    crate::script_clock::start_time_limit(limit_seconds);
}

/// Prints a warning nphp wrote when it compiled (`message_length` bytes,
/// of the level `notice_level`) at the place `place_record`, in the
/// frame `frame_pointer`, after the warnings that wait: as
/// [`nphp_print_notices`] prints those, and gives what it gives.
///
/// # Safety
/// As [`nphp_print_notices`]; the message is `message_length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_print_warning(
    message_bytes: *const u8,
    message_length: u64,
    notice_level: i64,
    place_record: *const u8,
    frame_pointer: u64,
) -> u64 {
    // Safety: the code passes a warning in its constant data and its length.
    let message_bytes = unsafe { core::slice::from_raw_parts(message_bytes, message_length as usize) };
    let mut output_writer = OutputWriter::create_output();
    // Safety: as this function's contract.
    let stop_length = unsafe { write_notices(&mut output_writer, place_record, frame_pointer) };
    if stop_length != 0 {
        output_writer.flush_bytes();
        return stop_length;
    }
    // Safety: as this function's contract; the message is a slice.
    let handler_answer = unsafe {
        call_error_handler(&mut output_writer, notice_level, message_bytes, place_record, frame_pointer)
    };
    match handler_answer & HANDLER_ANSWER_MASK {
        HANDLER_FAILED => {
            output_writer.flush_bytes();
            return handler_answer >> 2;
        }
        HANDLER_TAKEN => {
            output_writer.flush_bytes();
            return 0;
        }
        _ => {}
    }
    if notice_level & read_error_level() != 0 {
        // Safety: as this function's contract.
        let (warning_line, warning_part, _) = unsafe { read_place(place_record) };
        // No place: a warning about the settings, before the script.
        show_notice(
            &mut output_writer,
            notice_level,
            message_bytes,
            (!place_record.is_null()).then_some(warning_part),
            warning_line,
        );
    }
    output_writer.flush_bytes();
    0
}

/// Calls the error handler for an error of `notice_level` with this
/// message (an entry the runtime kept: `E_USER_ERROR`'s holds its call's
/// frame too), through the routine of the piece of the runtime that set
/// one ([`crate::error_handlers::ErrorHandlerRoutine`]), which gives
/// what it did; [`HANDLER_NONE`] when none is set. The output written so
/// far comes first.
///
/// # Safety
/// As [`nphp_print_notices`].
#[inline(never)]
unsafe fn call_error_handler(
    output_writer: &mut OutputWriter,
    notice_level: i64,
    message_bytes: &[u8],
    place_record: *const u8,
    frame_pointer: u64,
) -> u64 {
    let Some(handler_state) = find_handler_state() else {
        return HANDLER_NONE;
    };
    output_writer.flush_bytes();
    // Safety: the routine is the one the piece that set the handler wrote;
    // the message is a live slice, and the place and frame are the caller's.
    unsafe {
        (handler_state.call_routine)(
            notice_level,
            message_bytes.as_ptr(),
            message_bytes.len() as u64,
            place_record,
            frame_pointer,
        )
    }
}

/// Ends the report code from `eval` began ([`BEGUN_REPORT_KIND`]) with
/// the frames of the compiled code, started as `report_head` says.
///
/// # Safety
/// As [`nphp_report_stop`]; `message_rest` is a message of that kind.
unsafe fn write_begun_report(
    output_writer: &mut OutputWriter,
    report_head: ReportHead,
    message_rest: &[u8],
    place_record: *const u8,
    frame_pointer: u64,
) {
    // Safety: as this function's contract; a message cut short gives none.
    let Some((report_bytes, head_number)) = (unsafe { read_begun_report(message_rest) }) else {
        return;
    };
    // The head may hold any byte of the script's texts; what follows it, no 0
    // byte but those between its parts.
    let (head_text, head_rest) =
        report_bytes.split_at(((head_number >> 1) as usize).min(report_bytes.len()));
    let mut report_parts = head_rest.split(|&report_byte| report_byte == 0).skip(1);
    output_writer.write_fatal_head(report_head);
    if head_number & 1 != 0 {
        write_stop_place_text(output_writer, head_text, place_record);
    } else {
        write_named_text(output_writer, head_text);
    }
    let tail_text = report_parts.next().unwrap_or_default();
    // Safety: as this function's contract.
    let (stop_line, stop_part, inline_record) = unsafe { read_place(place_record) };
    let mut frame_count = 0;
    // With no memory left, PHP shows only the call that ran.
    let frame_limit = if check_exhausted_message(head_text) { 1 } else { u32::MAX };
    for frame_text in report_parts.take(frame_limit as usize) {
        match frame_text.split_first() {
            Some((&PLACE_FRAME_MARK, call_text)) => {
                // A function for the end that code from `eval` declared: no
                // place.
                let call_place = (!place_record.is_null()).then_some((stop_part, stop_line));
                write_frame_head(output_writer, frame_count, call_place);
                output_writer.write_bytes(call_text);
            }
            _ => {
                output_writer.start_frame(frame_count);
                write_named_text(output_writer, frame_text);
            }
        }
        output_writer.write_bytes(b"\n");
        frame_count += 1;
    }
    if !inline_record.is_null() && frame_count < frame_limit {
        // Safety: the record of the copied call comes from the place's
        // record, and its values are in the frame of the code at that place.
        frame_count = unsafe {
            write_inline_frame(output_writer, (frame_count, frame_limit), inline_record, frame_pointer)
        };
    }
    frame_count =
        // Safety: the walk reads only addresses it found on the script's
        // stack.
        unsafe { write_frames(output_writer, (frame_count, frame_limit), frame_pointer, false) };
    output_writer.finish_frames(frame_count);
    output_writer.write_bytes(tail_text);
}

/// A report's text, with the place the compiled code stopped, as
/// `<path> on line <line>`, where it has [`STOP_PLACE_MARK`].
fn write_stop_place_text(output_writer: &mut OutputWriter, report_text: &[u8], place_record: *const u8) {
    let mut text_parts = report_text.split(|&text_byte| text_byte == STOP_PLACE_MARK);
    if place_record.is_null() {
        // A call with no place (a function for the end): PHP names none.
        for text_part in text_parts {
            write_named_text(output_writer, text_part.strip_suffix(b" in ").unwrap_or(text_part));
        }
        return;
    }
    write_named_text(output_writer, text_parts.next().unwrap_or_default());
    for text_part in text_parts {
        // Safety: the place is not null here, and is a record nphp wrote.
        let (stop_line, stop_part, _) = unsafe { read_place(place_record) };
        write_site_path(output_writer, stop_part);
        let _ = write!(output_writer, " on line {stop_line}");
        output_writer.write_bytes(text_part);
    }
}

/// nphp's message for one of its own limits, on stderr: `nphp: error:`,
/// the text, the file's path below the root and the line.
///
/// # Safety
/// As [`nphp_report_stop`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_write_own_stop(
    message_bytes: *const u8,
    message_length: u64,
    place_record: *const u8,
) {
    // Safety: as nphp_report_stop's message.
    let message_bytes = unsafe { core::slice::from_raw_parts(message_bytes, message_length as usize) };
    let message_text = message_bytes
        .get(1..)
        .unwrap_or_default()
        .split(|&message_byte| message_byte == 0)
        .next()
        .unwrap_or_default();
    // Safety: as this function's contract.
    let (stop_line, stop_part, _) = unsafe { read_place(place_record) };
    let mut error_writer = OutputWriter::create_error();
    error_writer.write_bytes(b"nphp: error: ");
    error_writer.write_bytes(message_text);
    error_writer.write_bytes(b" in ");
    error_writer.write_bytes(stop_part);
    let _ = writeln!(error_writer, " on line {stop_line}");
    error_writer.flush_bytes();
}

/// Shows a warning, a notice or a deprecation of `notice_level`, at the
/// file's part `place_part` (`Unknown` for none) and `line_number`.
#[inline(never)]
fn show_notice(
    output_writer: &mut OutputWriter,
    notice_level: i64,
    message_bytes: &[u8],
    place_part: Option<&[u8]>,
    line_number: u32,
) {
    show_report(output_writer, &|output_writer, report_head| {
        let _ = report_head.write_head(find_level_label(notice_level), output_writer);
        output_writer.write_bytes(message_bytes);
        let _ = output_writer.write_str(" in ");
        match place_part {
            Some(place_part) => write_site_path(output_writer, place_part),
            None => output_writer.write_bytes(b"Unknown"),
        }
        let _ = writeln!(output_writer, " on line {line_number}");
    });
}

/// Writes a report as `display_errors` and `log_errors` say: to the
/// log (the error output) first, then on the output, through
/// `output_writer`, or on the error output.
#[inline(never)]
fn show_report(
    output_writer: &mut OutputWriter,
    write_report: &dyn Fn(&mut OutputWriter, ReportHead),
) {
    // Safety: the field is in the program's data, mapped and written when it
    // starts.
    let show_rule = ShowRule::read_field_value(unsafe { *(SHOW_RULE_ADDRESS as *const u64) });
    for report_head in show_rule.find_report_heads() {
        if report_head.is_error_stream() {
            let mut error_writer = OutputWriter::create_error();
            write_report(&mut error_writer, report_head);
            error_writer.flush_bytes();
        } else {
            write_report(output_writer, report_head);
        }
    }
}

/// The level `error_reporting` gives.
fn read_error_level() -> i64 {
    // Safety: the field is in the program's data, mapped and written when it
    // starts.
    unsafe { *(ERROR_LEVEL_ADDRESS as *const i64) ^ E_ALL }
}

/// Writes the warnings that wait ([`nphp_print_notices`]), and lets go
/// of their block; gives what that gives.
///
/// # Safety
/// As [`nphp_print_notices`].
unsafe fn write_notices(output_writer: &mut OutputWriter, place_record: *const u8, frame_pointer: u64) -> u64 {
    // Safety: the field is in the program's data, null or a block
    // keep_message made.
    let pending_block = unsafe { *(PENDING_ADDRESS as *const *mut TextBlock) };
    if pending_block.is_null() {
        return 0;
    }
    // Safety: the block is taken off the field: a warning the handler gives
    // goes to a new one, and this one is released once, below.
    unsafe { *(PENDING_ADDRESS as *mut u64) = 0 };
    // Safety: as this function's contract.
    let (stop_line, stop_part, _) = unsafe { read_place(place_record) };
    // Safety: the block is live: it was just taken off the field and is
    // released only below.
    let block_bytes = unsafe { find_text_bytes(pending_block) };
    // The used length, the block's size, then the entries.
    // Safety: the block starts with its used length, then its size, as
    // keep_message writes it.
    let used_length = unsafe { *(block_bytes as *const u64) } as usize;
    let mut entry_offset = 16;
    while entry_offset + 16 <= used_length + 16 {
        // Safety: keep_message wrote each entry inside the used length,
        // 8-byte aligned: its level, its length, then its bytes, so an offset
        // at most the used length starts one.
        let (notice_level, notice_length) = unsafe {
            (
                *(block_bytes.add(entry_offset) as *const i64),
                *(block_bytes.add(entry_offset + 8) as *const u64) as usize,
            )
        };
        // Safety: the entry's bytes are inside the block, as keep_message
        // wrote them.
        let notice_bytes =
            unsafe { core::slice::from_raw_parts(block_bytes.add(entry_offset + 16), notice_length) };
        entry_offset += (16 + notice_length).next_multiple_of(8);
        if notice_level == LATE_VALUE_FLAG {
            // Safety: the entry is three words: the address of a cell of
            // the program's and the value that goes there.
            unsafe {
                let late_words = notice_bytes.as_ptr().cast::<u64>();
                let target_cell = *late_words as *mut ValueCell;
                release_value(target_cell);
                *target_cell = ValueCell {
                    cell_payload: *late_words.add(1),
                    cell_tag: *late_words.add(2),
                };
            }
            continue;
        }
        let is_declined = notice_level & DECLINED_LEVEL_FLAG != 0;
        let notice_level = notice_level & !DECLINED_LEVEL_FLAG;
        if notice_level == crate::php_messages::THROWN_LEVEL {
            let message_length = crate::value_cells::write_stop(ThrownClass::Error as u8, |message_writer| {
                message_writer.write_bytes(notice_bytes)
            });
            // Safety: the block came from keep_message, uncounted, and
            // nothing else holds it now.
            unsafe { release_uncounted(pending_block) };
            return message_length;
        }
        let handler_answer = if is_declined {
            HANDLER_NONE
        } else {
            // Safety: as this function's contract; the message is a live
            // slice of the block.
            unsafe {
                call_error_handler(output_writer, notice_level, notice_bytes, place_record, frame_pointer)
            }
        };
        match handler_answer & HANDLER_ANSWER_MASK {
            HANDLER_TAKEN => {}
            HANDLER_FAILED => {
                // Safety: the block came from keep_message, uncounted, and
                // nothing else holds it now.
                unsafe { release_uncounted(pending_block) };
                return handler_answer >> 2;
            }
            _ => {
                if notice_level & read_error_level() != 0 {
                    // A function for the end: no place.
                    let place_part = (!place_record.is_null()).then_some(stop_part);
                    show_notice(output_writer, notice_level, notice_bytes, place_part, stop_line);
                }
            }
        }
    }
    // Kept for the next message.
    // Safety: the block came from keep_message, uncounted, and nothing else
    // holds it now.
    unsafe { crate::error_handlers::release_pending(pending_block) };
    0
}

/// `#<count> <path>(<line>): ` (`[internal function]: ` with no place).
fn write_frame_head(output_writer: &mut OutputWriter, frame_count: u32, call_place: Option<(&[u8], u32)>) {
    output_writer.start_frame(frame_count);
    match call_place {
        Some((call_part, call_line)) => {
            write_site_path(output_writer, call_part);
            let _ = write!(output_writer, "({call_line}): ");
        }
        None => {
            let _ = output_writer.write_str("[internal function]: ");
        }
    }
}

/// `name(value, value)`, the values from `parameter_cells`.
fn write_call_text(output_writer: &mut OutputWriter, function_name: &[u8], parameter_views: &mut dyn Iterator<Item = crate::value_rules::ValueView<'_>>) {
    write_named_text(output_writer, function_name);
    let _ = crate::php_messages::write_call_frame(b"", parameter_views, output_writer);
    output_writer.write_bytes(b"\n");
}

/// The frame of a call whose function's body was copied into its caller,
/// which runs in the frame at `frame_pointer`, then those of the copied
/// calls it was made in; at most `frame_limit` frames in all. Gives the
/// count of frames after them.
///
/// # Safety
/// `inline_record` is a record of a copied call nphp wrote, whose
/// values are cells of the frame at `frame_pointer` that hold values.
unsafe fn write_inline_frame(
    output_writer: &mut OutputWriter,
    (mut frame_count, frame_limit): (u32, u32),
    mut inline_record: *const u8,
    frame_pointer: u64,
) -> u32 {
    while !inline_record.is_null() && frame_count < frame_limit {
        // Safety: as this function's contract; the record of the call it
        // was made in is one too, with values in the same frame.
        unsafe {
            frame_count = write_copied_call(output_writer, (frame_count, frame_limit), inline_record, frame_pointer);
            inline_record = *(inline_record.add(24) as *const u64) as *const u8;
        }
    }
    frame_count
}

/// The frame of one copied call, then that of the call of
/// `call_user_func` that made it, if one did.
///
/// # Safety
/// As [`write_inline_frame`].
unsafe fn write_copied_call(
    output_writer: &mut OutputWriter,
    (frame_count, frame_limit): (u32, u32),
    inline_record: *const u8,
    frame_pointer: u64,
) -> u32 {
    // Safety: a record of a copied call nphp wrote has the four numbers,
    // the count of call_user_func's values and an address, a kind and a value for each
    // parameter, then the name's and the path's bytes, and what
    // call_user_func's frame shows; each value is a cell of the frame
    // running that code or a cell at a fixed address.
    unsafe {
        let call_line = *(inline_record as *const u32);
        let name_length = *(inline_record.add(4) as *const u32) as usize;
        let parameter_count = *(inline_record.add(8) as *const u32) as usize;
        let part_length = *(inline_record.add(12) as *const u32) as usize;
        let user_count = *(inline_record.add(16) as *const u64) as usize;
        let parameter_start = inline_record.add(INLINE_HEADER_SIZE);
        let name_start = parameter_start.add(16 * parameter_count);
        let function_name = core::slice::from_raw_parts(name_start, name_length);
        let caller_part = core::slice::from_raw_parts(name_start.add(name_length), part_length);
        let read_view = |parameter_index: usize| {
            let descriptor = parameter_start.add(16 * parameter_index);
            read_parameter_view(
                *(descriptor as *const u64),
                *(descriptor.add(8) as *const u64),
                frame_pointer,
            )
        };
        let call_place = Some((caller_part, call_line));
        write_frame_head(output_writer, frame_count, call_place.filter(|_| user_count == 0));
        write_call_text(output_writer, function_name, &mut (0..parameter_count).map(read_view));
        if user_count == 0 || frame_count + 1 >= frame_limit {
            return frame_count + 1;
        }
        let user_start = name_start.add(name_length + part_length);
        write_frame_head(output_writer, frame_count + 1, call_place);
        // The function's name, then each value: its parameter and its name.
        let mut next_start = user_start;
        let callback_name = read_counted_bytes(&mut next_start);
        let read_value = |value_index: usize| {
            let mut value_start = next_start;
            for _ in 0..value_index {
                value_start = value_start.add(4);
                read_counted_bytes(&mut value_start);
            }
            let parameter_index = (value_start as *const u32).read_unaligned() as usize;
            value_start = value_start.add(4);
            (parameter_index, read_counted_bytes(&mut value_start))
        };
        let value_count = user_count - 1;
        let first_named = (0..value_count)
            .find(|&value_index| !read_value(value_index).1.is_empty())
            .unwrap_or(value_count);
        let user_views = core::iter::once(crate::value_rules::ValueView::TextBytes(callback_name))
            .chain((0..value_count).map(|value_index| read_view(read_value(value_index).0)));
        let _ = crate::php_messages::write_named_frame(
            b"call_user_func",
            user_views,
            first_named + 1,
            |name_index| read_value(first_named + name_index).1,
            output_writer,
        );
        output_writer.write_bytes(b"\n");
    }
    frame_count + 2
}

/// The bytes at `next_start`, after their length (4 bytes, not aligned);
/// moves it past them.
///
/// # Safety
/// `next_start` points to such bytes, which nphp wrote.
unsafe fn read_counted_bytes<'record>(next_start: &mut *const u8) -> &'record [u8] {
    // Safety: the length comes first, then that many bytes.
    unsafe {
        let byte_count = (*next_start as *const u32).read_unaligned() as usize;
        let first_byte = next_start.add(4);
        *next_start = first_byte.add(byte_count);
        core::slice::from_raw_parts(first_byte, byte_count)
    }
}

/// Where a parameter's value is, by its kind: 0, a cell at `value` bytes
/// from the frame's start; 1, a cell at the address `value`; 2, the
/// whole number `value`.
///
/// # Safety
/// As [`write_inline_frame`], for one of the record's parameters.
unsafe fn read_parameter_view<'cell>(
    parameter_kind: u64,
    parameter_value: u64,
    frame_pointer: u64,
) -> crate::value_rules::ValueView<'cell> {
    match parameter_kind {
        // Safety: the offset is one nphp wrote for a cell of this frame,
        // which holds a value at every place that names it.
        0 => unsafe { view_cell(frame_pointer.wrapping_add(parameter_value) as *const ValueCell) },
        // Safety: the address is one of a cell nphp wrote, which holds a
        // value.
        1 => unsafe { view_cell(parameter_value as *const ValueCell) },
        _ => crate::value_rules::ValueView::IntegerNumber(parameter_value as i64),
    }
}

/// The frames of the calls and includes that run, innermost first, from
/// the frame at `frame_pointer`; gives the count of frames after them.
///
/// # Safety
/// `frame_pointer` is 0 or the frame of the code that runs; the
/// program's stack and table of call places are as its code left them.
unsafe fn write_frames(
    output_writer: &mut OutputWriter,
    (mut frame_count, frame_limit): (u32, u32),
    mut frame_pointer: u64,
    mut skips_include: bool,
) -> u32 {
    // Safety: the field is in the program's data, written when it starts.
    let (stack_top, stack_bottom) = unsafe {
        (
            *((DATA_ADDRESS + u64::from(STACK_TOP_FIELD)) as *const u64),
            // The whole stack: the limit of calls moves with the memory
            // limit (epic 16, story 5).
            (*((DATA_ADDRESS + u64::from(STACK_TOP_FIELD)) as *const u64))
                .saturating_sub(crate::value_rules::FRAME_MEMORY_SIZE),
        )
    };
    let is_on_stack = |stack_address: u64| {
        stack_address >= stack_bottom && stack_address.saturating_add(8) <= stack_top
    };
    // Safety: the field is in the program's data: 0, or the latest record of
    // an include that runs, on the stack.
    let mut include_record = unsafe { *((DATA_ADDRESS + u64::from(INCLUDE_TOP_FIELD)) as *const u64) };
    // A few million frames at most: the calls nest no deeper.
    for _ in 0..u32::MAX {
        if frame_count >= frame_limit {
            break;
        }
        // The includes that run in this frame, the latest first. Each
        // record: its pad, its include's record, the frame, the record
        // before.
        while include_record != 0 && is_on_stack(include_record + 24) {
            // Safety: the record's last field is on the stack, checked above,
            // and the record's 32 bytes are all above the stack's bottom
            // margin.
            let (include_data, include_frame, previous_record) = unsafe {
                (
                    *((include_record + 8) as *const u64) as *const u8,
                    *((include_record + 16) as *const u64),
                    *((include_record + 24) as *const u64),
                )
            };
            if include_frame != frame_pointer {
                break;
            }
            if skips_include {
                skips_include = false;
            } else if frame_count < frame_limit {
                // Safety: an include's record points to the data nphp wrote
                // for it.
                unsafe { write_include_frame(output_writer, frame_count, include_data) };
                frame_count += 1;
            }
            include_record = previous_record;
        }
        if frame_count >= frame_limit
            || frame_pointer < 16
            || !is_on_stack(frame_pointer - 16)
            || !is_on_stack(frame_pointer - 8)
        {
            break;
        }
        // Safety: both 8-byte words below the frame pointer are on the stack,
        // checked above.
        let return_address = unsafe { *((frame_pointer - 16) as *const u64) };
        let Some((call_kind, call_record)) = find_call_place(return_address) else {
            break;
        };
        let mut handler_inline = core::ptr::null();
        // Code from `eval` called this function: it knows the place, and
        // has the next frames.
        let mut is_eval_call = false;
        // The call of `call_user_func` that made this one, when it gives
        // values by name.
        let mut user_state: *const NamedState = core::ptr::null();
        // The same, when a call by name found it: its values.
        let mut user_values: Option<crate::call_places::UserValues> = None;
        let call_place = match call_kind {
            // Safety: a record of a call has its place's address first.
            CALL_KIND => (unsafe { *(call_record as *const u64) }) as *const u8,
            ENTRANCE_KIND => {
                // The call by name, whose return address is above the
                // frame its entrance made.
                // Safety: a record of an entrance has the frame's size at 16
                // bytes.
                let frame_size = u64::from(unsafe { *(call_record.add(16) as *const u32) });
                let outer_address = frame_pointer.wrapping_add(frame_size + 8);
                if !is_on_stack(outer_address) {
                    break;
                }
                // Safety: the address is on the stack, checked above.
                match find_call_place(unsafe { *(outer_address as *const u64) }) {
                    Some((FOUND_KIND, found_record)) => {
                        // Safety: the record is one nphp wrote; the word
                        // below the frame, checked above, is the caller's
                        // frame.
                        unsafe {
                            let found_record = &*(found_record as *const FoundRecord);
                            let caller_frame = *((frame_pointer - 8) as *const u64);
                            user_values = found_record.find_user_values(caller_frame);
                            // A call in a copied body: the copied call is the
                            // next frame.
                            handler_inline = read_place(found_record.place_record).2;
                            found_record.place_record
                        }
                    }
                    Some((NAMED_KIND, found_place)) => {
                        user_state = (outer_address + 8) as *const NamedState;
                        // Safety: the code that made the call keeps the state
                        // there while it runs.
                        if !unsafe { (*user_state).is_user_call() } {
                            user_state = core::ptr::null();
                        }
                        found_place
                    }
                    // The runtime called it (an error handler): the place
                    // its routine keeps, whose inlined call is the next
                    // frame.
                    Some((HANDLER_KIND, _)) if is_on_stack(outer_address + 8) => {
                        // Safety: the 8 bytes above the return address are on
                        // the stack, checked in the match's guard; the
                        // handler's routine keeps a place record there, or 0.
                        let handler_place = unsafe { *((outer_address + 8) as *const u64) } as *const u8;
                        // Safety: the place is null or a record nphp wrote.
                        handler_inline = unsafe { read_place(handler_place) }.2;
                        handler_place
                    }
                    Some((EVAL_KIND, _)) => {
                        is_eval_call = true;
                        core::ptr::null()
                    }
                    _ => core::ptr::null(),
                }
            }
            _ => break,
        };
        // Safety: the record is one the table of call places names: the
        // name's length, how many parameters, the slot that counts the call's
        // values (u32::MAX for none), then the name's bytes; the parameters
        // are the first cells of this frame, which hold values, and the extra
        // values the list after the count's cell holds.
        unsafe {
            let name_length = *(call_record.add(8) as *const u32) as usize;
            let parameter_count = *(call_record.add(12) as *const u32) as usize;
            let count_slot = *(call_record.add(20) as *const u32);
            let function_name = core::slice::from_raw_parts(call_record.add(24), name_length);
            let place_item = if call_place.is_null() {
                None
            } else {
                let (call_line, call_part, _) = read_place(call_place);
                Some((call_part, call_line))
            };
            let is_user_call = !user_state.is_null() || user_values.is_some();
            let inner_place = if is_user_call { None } else { place_item };
            if is_eval_call {
                output_writer.start_frame(frame_count);
                output_writer.write_bytes(&[PLACE_FRAME_MARK]);
            } else {
                write_frame_head(output_writer, frame_count, inner_place);
            }
            // A function that keeps its call's values: as many as the
            // call gave, those past its parameters in its list.
            let (argument_count, argument_list) = match count_slot {
                u32::MAX => (parameter_count, 0),
                GIVEN_COUNT_SLOT => {
                    let given_count = (0..parameter_count).position(|parameter_index| {
                        let parameter_address = frame_pointer + 16 * parameter_index as u64;
                        read_tag(parameter_address as *const ValueCell) == UNSET_TAG
                    });
                    (given_count.unwrap_or(parameter_count), 0)
                }
                _ => {
                    let count_cell = (frame_pointer + 16 * u64::from(count_slot)) as *const u64;
                    // The list's cell holds a list (as a string's block,
                    // [`crate::native_layout::STORE_TAG`]), or the values
                    // past the parameters follow it in the frame (since
                    // improvement 15.2): the list's 32 bytes of head are
                    // then counted back from them.
                    if *count_cell.add(3) as u8 == crate::native_layout::STORE_TAG {
                        (*count_cell as usize, *count_cell.add(2))
                    } else {
                        (*count_cell as usize, count_cell as u64)
                    }
                }
            };
            let mut parameter_views = (0..argument_count).map(|argument_index| {
                if argument_index < parameter_count {
                    view_cell((frame_pointer + 16 * argument_index as u64) as *const ValueCell)
                } else {
                    // The list: 32 bytes of head, then its cells.
                    view_cell(
                        (argument_list + 32 + 16 * (argument_index - parameter_count) as u64)
                            as *const ValueCell,
                    )
                }
            });
            write_call_text(output_writer, function_name, &mut parameter_views);
            if !user_state.is_null() && frame_count + 1 < frame_limit {
                frame_count += 1;
                write_frame_head(output_writer, frame_count, place_item);
                let _ = write_user_call(&*user_state, output_writer);
                output_writer.write_bytes(b"\n");
            }
            if let Some((own_name, first_cell, value_count)) = user_values
                && frame_count + 1 < frame_limit
            {
                frame_count += 1;
                write_frame_head(output_writer, frame_count, place_item);
                let mut value_views =
                    (0..value_count).map(|value_index| view_cell(first_cell.add(value_index)));
                write_call_text(output_writer, own_name.as_bytes(), &mut value_views);
            }
        }
        frame_count += 1;
        if is_eval_call {
            break;
        }
        // Safety: the word is on the stack, checked above.
        frame_pointer = unsafe { *((frame_pointer - 8) as *const u64) };
        if !handler_inline.is_null() {
            // Safety: the record of the copied call comes from the handler's
            // place record, and its values are in the frame that called it.
            frame_count = unsafe {
            write_inline_frame(output_writer, (frame_count, frame_limit), handler_inline, frame_pointer)
        };
        }
    }
    frame_count
}

/// `include('/path')`, at the include's place; `include()` for the
/// innermost frame.
///
/// # Safety
/// `include_data` is the record of an include nphp wrote.
unsafe fn write_include_frame(output_writer: &mut OutputWriter, frame_count: u32, include_data: *const u8) {
    // Safety: a record of an include nphp wrote has its place's address, the
    // word's length, the path's length, then their bytes.
    unsafe {
        let place_record = *(include_data as *const u64) as *const u8;
        let word_length = *(include_data.add(8) as *const u32) as usize;
        let part_length = *(include_data.add(12) as *const u32) as usize;
        let include_word = core::slice::from_raw_parts(include_data.add(16), word_length);
        let included_part = core::slice::from_raw_parts(include_data.add(16 + word_length), part_length);
        let (include_line, include_part, _) = read_place(place_record);
        write_frame_head(output_writer, frame_count, Some((include_part, include_line)));
        output_writer.write_bytes(include_word);
        // PHP leaves the path out when the file's own code stops the
        // script (`shorten_first_frame`).
        if frame_count == 0 {
            output_writer.write_bytes(b"()\n");
            return;
        }
        output_writer.write_bytes(b"(");
        // The path as a stack trace shows a string: quoted, cut after 15
        // bytes.
        let mut path_writer = PathCollector::default();
        visit_site_path(included_part, |path_piece| path_writer.add_bytes(path_piece));
        let _ = crate::php_messages::write_trace_value(
            crate::value_rules::ValueView::TextBytes(path_writer.find_bytes()),
            output_writer,
        );
        output_writer.write_bytes(b")\n");
    }
}

/// Writes a path below the root with the root before it.
#[inline(never)]
fn write_site_path(output_writer: &mut OutputWriter, path_part: &[u8]) {
    visit_site_path(path_part, |path_piece| output_writer.write_bytes(path_piece));
}

/// Writes a text that may have names of closures, whose paths nphp marks
/// (`{closure:`, [`PATH_START`]): with the root before them.
fn write_named_text(output_writer: &mut OutputWriter, named_text: &[u8]) {
    const MARKED_HEAD: &[u8] = b"{closure:\x01";
    let mut text_rest = named_text;
    while let Some(name_start) = text_rest
        .windows(MARKED_HEAD.len())
        .position(|text_part| text_part == MARKED_HEAD)
    {
        // The offsets are positions found in the text, so the slices stay
        // inside it.
        let name_end = text_rest[name_start..]
            .iter()
            .position(|&text_byte| text_byte == PATH_END)
            .map_or(text_rest.len(), |end_offset| name_start + end_offset + 1);
        write_marked_text(output_writer, &text_rest[..name_end]);
        text_rest = &text_rest[name_end..];
    }
    output_writer.write_bytes(text_rest);
}

/// Writes a text nphp wrote when it compiled, with the root before each
/// path it marks.
fn write_marked_text(output_writer: &mut OutputWriter, marked_text: &[u8]) {
    let mut text_rest = marked_text;
    // The offsets are positions found in the text, so the slices stay
    // inside it.
    while let Some(start_offset) = text_rest.iter().position(|&text_byte| text_byte == PATH_START) {
        output_writer.write_bytes(&text_rest[..start_offset]);
        let path_rest = &text_rest[start_offset + 1..];
        let end_offset = path_rest
            .iter()
            .position(|&text_byte| text_byte == PATH_END)
            .unwrap_or(path_rest.len());
        write_site_path(output_writer, &path_rest[..end_offset]);
        text_rest = path_rest.get(end_offset + 1..).unwrap_or_default();
    }
    output_writer.write_bytes(text_rest);
}

/// The first bytes of a full path, enough for a stack trace (which cuts a
/// string after 15 bytes, and needs to know there are more).
#[derive(Default)]
struct PathCollector {
    path_bytes: [u8; 32],
    path_length: usize,
}

impl PathCollector {
    fn add_bytes(&mut self, added_bytes: &[u8]) {
        // At most the room left: the slices stay inside the buffer.
        let taken_length = added_bytes.len().min(self.path_bytes.len() - self.path_length);
        self.path_bytes[self.path_length..self.path_length + taken_length]
            .copy_from_slice(&added_bytes[..taken_length]);
        self.path_length += taken_length;
    }

    fn find_bytes(&self) -> &[u8] {
        &self.path_bytes[..self.path_length]
    }
}

/// Bytes for the program's output (through its routine, after what the
/// script printed), for stderr, or for a call of code from `eval`
/// ([`EvalGuard`]), a few at a time. The buffer's bytes
/// past `buffer_length` are not written yet: a message that prints
/// nothing (one a handler takes) costs no time to clear them.
struct OutputWriter {
    buffer_bytes: [core::mem::MaybeUninit<u8>; OUTPUT_BUFFER_SIZE],
    buffer_length: usize,
    writer_target: WriterTarget,
}

/// Where an [`OutputWriter`]'s bytes go.
#[derive(Clone, Copy)]
enum WriterTarget {
    ProgramOutput,
    ErrorStream,
    KeptReport(unsafe extern "C" fn(u64, *const u8, u64), ReportPart),
}

/// The size of [`OutputWriter`]'s buffer.
const OUTPUT_BUFFER_SIZE: usize = 512;

impl OutputWriter {
    fn create_output() -> OutputWriter {
        OutputWriter {
            buffer_bytes: [core::mem::MaybeUninit::uninit(); OUTPUT_BUFFER_SIZE],
            buffer_length: 0,
            writer_target: WriterTarget::ProgramOutput,
        }
    }

    fn create_error() -> OutputWriter {
        OutputWriter {
            writer_target: WriterTarget::ErrorStream,
            ..OutputWriter::create_output()
        }
    }

    fn create_kept(eval_guard: &EvalGuard) -> OutputWriter {
        OutputWriter {
            writer_target: WriterTarget::KeptReport(eval_guard.keep_routine, ReportPart::ReportHead),
            ..OutputWriter::create_output()
        }
    }

    /// What a fatal error's report starts with; a kept one gets it where it
    /// is shown.
    fn write_fatal_head(&mut self, report_head: ReportHead) {
        if !matches!(self.writer_target, WriterTarget::KeptReport(..)) {
            let _ = report_head.write_head("Fatal error", self);
        }
    }

    /// The number of a stack trace's frame; a kept report's frames get
    /// theirs where it is shown.
    #[inline(never)]
    fn start_frame(&mut self, frame_count: u32) {
        if self.begin_part(ReportPart::CallFrames) {
            self.write_bytes(&[0]);
        } else {
            let _ = write!(self, "#{frame_count} ");
        }
    }

    /// The last line of a stack trace, after so many frames.
    fn finish_frames(&mut self, frame_count: u32) {
        if !self.begin_part(ReportPart::ReportTail) {
            let _ = writeln!(self, "#{frame_count} {{main}}");
        }
    }

    /// What is written from here on is of this part of a kept report;
    /// whether it is one.
    fn begin_part(&mut self, report_part: ReportPart) -> bool {
        let WriterTarget::KeptReport(keep_routine, last_part) = self.writer_target else {
            return false;
        };
        if last_part != report_part {
            self.flush_bytes();
            self.writer_target = WriterTarget::KeptReport(keep_routine, report_part);
        }
        true
    }

    // Called from many places: a copy of it in each took 9 KB of every
    // compiled program.
    #[inline(never)]
    fn write_bytes(&mut self, mut written_bytes: &[u8]) {
        while !written_bytes.is_empty() {
            if self.buffer_length == self.buffer_bytes.len() {
                self.flush_bytes();
            }
            // At most the room left: the slices stay inside the buffer.
            let taken_length = written_bytes.len().min(self.buffer_bytes.len() - self.buffer_length);
            for (buffer_byte, &written_byte) in self.buffer_bytes
                [self.buffer_length..self.buffer_length + taken_length]
                .iter_mut()
                .zip(&written_bytes[..taken_length])
            {
                buffer_byte.write(written_byte);
            }
            self.buffer_length += taken_length;
            written_bytes = &written_bytes[taken_length..];
        }
    }

    #[inline(never)]
    fn flush_bytes(&mut self) {
        // The length is never more than the buffer's (`write_bytes`).
        // Safety: write_bytes wrote the bytes before `buffer_length`.
        let written_bytes = unsafe {
            core::slice::from_raw_parts(self.buffer_bytes.as_ptr().cast::<u8>(), self.buffer_length)
        };
        match self.writer_target {
            WriterTarget::ErrorStream => crate::php_messages::write_error_stream(written_bytes),
            // Safety: the call that runs gave its routine, which copies the
            // buffer's bytes before it returns.
            WriterTarget::KeptReport(keep_routine, report_part) => unsafe {
                keep_routine(report_part as u64, written_bytes.as_ptr(), written_bytes.len() as u64)
            },
            WriterTarget::ProgramOutput => {
                // Safety: the field is in the program's data: 0, or the address
                // of its routine that prints.
                let output_link = unsafe { *((DATA_ADDRESS + u64::from(OUTPUT_LINK_FIELD)) as *const u64) };
                if output_link != 0 && !written_bytes.is_empty() {
                    // Safety: the field holds the address of the program's
                    // routine that prints, which is a C function taking bytes and
                    // a length.
                    let print_bytes: unsafe extern "C" fn(*const u8, u64) =
                        unsafe { core::mem::transmute(output_link) };
                    // Safety: the bytes are the buffer's, and the routine copies
                    // them before it returns.
                    unsafe { print_bytes(written_bytes.as_ptr(), written_bytes.len() as u64) };
                }
            }
        }
        self.buffer_length = 0;
    }
}

impl Write for OutputWriter {
    fn write_str(&mut self, written_text: &str) -> core::fmt::Result {
        self.write_bytes(written_text.as_bytes());
        Ok(())
    }
}
