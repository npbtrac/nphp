//! What `extension_calls.rs` needs of interpreter mode: where a call's
//! messages, errors, settings and what an extension keeps go. A compiled
//! program's is `runtime/extension_place.rs`.

use core::fmt::Write;
use core::ptr::NonNull;

use nphp_extension::LoadedExtension;
use nphp_extension::engine_side::{DropState, RawValue, ScriptResult};

use crate::extension_calls::{HostCall, create_raw_value, take_raw_value};
use crate::php_messages::ThrownClass;
use crate::script_interpreter::{ExtensionCaller, InstructionFailure};
use crate::script_value::ScriptValue;
use crate::value_rules::ValueView;

impl PlaceData {
    /// The interpreter that runs the call.
    fn find_caller(&mut self) -> &mut dyn ExtensionCaller {
        // Safety: it runs the call, and does nothing else until the call
        // is over; no other reference to it is used meanwhile.
        unsafe { &mut *self.extension_caller }
    }
}

/// Writes a message.
pub type WriteText<'text> = &'text dyn Fn(&mut dyn Write) -> core::fmt::Result;

/// What a call has beside its values.
pub struct PlaceData {
    /// The interpreter that runs the call, which waits meanwhile.
    pub extension_caller: *mut dyn ExtensionCaller,
    /// The extension, by its place in the list of them.
    pub extension_index: usize,
    /// Why the call stops the script, once it does.
    pub kept_failure: Option<InstructionFailure>,
}

/// Interpreter mode knows itself what runs.
pub type CallTrace = ();

/// The text a function writes, as nphp's own messages have it.
pub fn collect_text(write_text: WriteText<'_>) -> String {
    let mut message_text = String::new();
    let _ = write_text(&mut message_text);
    message_text
}

/// Whether the script may still hold a string of this many bytes: asked
/// before any memory is taken for it.
pub fn has_text_room(text_length: usize) -> bool {
    let text_length = text_length as u64;
    // The script's own limit first, whose error PHP gives.
    if !crate::script_value::reserve_block_bytes(text_length) {
        return false;
    }
    crate::script_value::release_block_bytes(text_length);
    text_length <= crate::native_layout::MAX_TEXT_TOTAL
}

/// Keeps a message of PHP's for the call's place in the script.
///
/// # Safety
/// `call_place` is that of the call that runs, as for each function here.
pub unsafe fn keep_message(
    call_place: *mut PlaceData,
    error_level: i64,
    write_text: WriteText<'_>,
) {
    // Safety: the caller's promise; nothing else holds the place now.
    let call_place = unsafe { &mut *call_place };
    call_place
        .find_caller()
        .keep_extension_message(error_level, collect_text(write_text));
}

/// Keeps an error of PHP's that ends the script; the number of the stop.
///
/// # Safety
/// As [`keep_message`].
pub unsafe fn stop_call(
    call_place: *mut PlaceData,
    thrown_class: Option<ThrownClass>,
    write_text: WriteText<'_>,
) -> u64 {
    let instruction_failure =
        InstructionFailure::create_thrown(thrown_class, collect_text(write_text));
    // Safety: as above.
    unsafe { keep_failure(call_place, instruction_failure) }
}

/// # Safety
/// As [`keep_message`].
unsafe fn keep_failure(call_place: *mut PlaceData, instruction_failure: InstructionFailure) -> u64 {
    // Safety: as above.
    unsafe { (*call_place).kept_failure = Some(instruction_failure) };
    0
}

/// Keeps that the script passed its memory limit.
///
/// # Safety
/// As [`keep_message`].
pub unsafe fn stop_memory(call_place: *mut PlaceData) -> u64 {
    let memory_failure = crate::script_memory::find_text_failure().into();
    // Safety: as above.
    unsafe { keep_failure(call_place, memory_failure) }
}

/// The end of a call that stops the script: its frame goes with the error.
///
/// # Safety
/// As [`keep_message`].
pub unsafe fn finish_stop(host_call: &HostCall<'_>, _stop_number: u64) -> RawValue {
    // Safety: as above.
    let call_place = unsafe { &mut *host_call.call_place };
    if let Some(instruction_failure) = &mut call_place.kept_failure {
        instruction_failure
            .add_call_frame(|| collect_text(&|frame_writer| host_call.write_frame(frame_writer)));
    }
    create_raw_value(ScriptValue::NoValue)
}

/// What the extension keeps for the request.
///
/// # Safety
/// As [`keep_message`].
pub unsafe fn open_state(
    call_place: *mut PlaceData,
    state_size: usize,
    drop_state: DropState,
) -> Option<(NonNull<u8>, bool)> {
    // Safety: as above.
    let call_place = unsafe { &mut *call_place };
    let extension_index = call_place.extension_index;
    call_place
        .find_caller()
        .open_extension_state(extension_index, state_size, drop_state)
}

/// The value of a setting now.
///
/// # Safety
/// As [`keep_message`]; the value stays until the setting changes.
pub unsafe fn read_setting(
    call_place: *mut PlaceData,
    setting_index: usize,
) -> Option<&'static [u8]> {
    // Safety: as above.
    let call_place = unsafe { &mut *call_place };
    let first_setting =
        crate::extension_registry::EXTENSION_ITEMS[call_place.extension_index].first_setting;
    let setting_value = call_place
        .find_caller()
        .read_extension_setting(first_setting + setting_index)?;
    // Safety: the caller's promise.
    Some(unsafe { core::slice::from_raw_parts(setting_value.as_ptr(), setting_value.len()) })
}

/// The number of the function a value names, or the stop of PHP's error,
/// whose text starts as `write_start` writes it.
///
/// # Safety
/// As [`keep_message`].
pub unsafe fn find_callable(
    call_place: *mut PlaceData,
    value_view: ValueView<'_>,
    write_start: WriteText<'_>,
) -> Result<i64, u64> {
    // Safety: as above.
    let found_function = unsafe {
        (*call_place)
            .find_caller()
            .find_extension_callable(value_view, write_start)
    };
    // Safety: as above.
    found_function
        .map_err(|instruction_failure| unsafe { keep_failure(call_place, instruction_failure) })
}

/// Calls a function of the script.
///
/// # Safety
/// As [`keep_message`]; the values' uses are handed over.
pub unsafe fn call_function(
    host_call: &HostCall<'_>,
    function_number: i64,
    argument_values: &mut [RawValue],
) -> ScriptResult {
    let argument_values = argument_values
        .iter_mut()
        .map(|raw_value| {
            let taken_value =
                core::mem::replace(raw_value, create_raw_value(ScriptValue::NullValue));
            // Safety: the caller's promise.
            unsafe { take_raw_value(taken_value) }
        })
        .collect();
    // Safety: as above; the call's own values stay where they are.
    let call_result = unsafe {
        (*host_call.call_place)
            .find_caller()
            .call_extension_callback(function_number, argument_values, &|frame_writer| {
                host_call.write_frame(frame_writer)
            })
    };
    call_result
        .map(create_raw_value)
        // Safety: as above.
        .map_err(|instruction_failure| unsafe {
            keep_failure(host_call.call_place, instruction_failure)
        })
}

/// The extensions nphp has.
///
/// # Safety
/// As [`keep_message`].
pub unsafe fn list_extensions(_call_place: *mut PlaceData) -> &'static [LoadedExtension] {
    crate::loaded_extensions::LOADED_EXTENSIONS
}

thread_local! {
    /// The address below which the script's thread has less than half of
    /// its stack left; 0 when it isn't known (a test's thread).
    static MIDDLE_ADDRESS: core::cell::Cell<usize> = const { core::cell::Cell::new(0) };
}

/// A script will run on this thread, whose stack has `stack_size` bytes
/// from here down.
pub fn note_script_stack(stack_size: usize) {
    MIDDLE_ADDRESS.set(find_stack_address().saturating_sub(stack_size / 2));
}

/// Whether an extension's function may call the script once more: the
/// stack has room for all else that nests (error handlers, `eval`).
pub fn has_stack_room() -> bool {
    find_stack_address() > MIDDLE_ADDRESS.get()
}

/// About where the stack is now.
#[inline(never)]
fn find_stack_address() -> usize {
    let stack_byte = 0u8;
    core::hint::black_box(&raw const stack_byte) as usize
}
