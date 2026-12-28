//! What `extension_calls.rs` needs of a compiled program: where a call's
//! messages, errors, settings and what an extension keeps go. Interpreter
//! mode's is `src/extension_place.rs`.
//!
//! A message waits for the program's code to print it with its place, and
//! an error is written where the code finds it (`value_cells.rs`), as
//! those of the other pieces of the runtime are.

use core::fmt::Write;
use core::mem::MaybeUninit;
use core::ptr::NonNull;

use nphp_extension::engine_side::{DropState, RawValue, ScriptResult};
use nphp_extension::{Extension, LoadedExtension};
use piece_extension::ExtensionEntry;

use crate::array_items::{ItemValue, allocate_bytes};
use crate::call_places::{
    CALL_KIND, ENTRANCE_KIND, FOUND_KIND, FoundRecord, NAMED_KIND, find_call_place,
};
use crate::error_handlers::HandlerCallRoutine;
use crate::extension_calls::{HostCall, create_raw_value, take_raw_value};
use crate::extension_links::find_extension_table;
use crate::native_layout::{
    CALLBACK_DEPTH_ADDRESS, CALL_RULE_ADDRESS, EVAL_SPOT_ADDRESS, CELL_SIZE, FAILED_CALL_TAG, HANDLER_CALL_ADDRESS, MESSAGE_ADDRESS, PENDING_ADDRESS,
    RETURN_CELL_ADDRESS, STORE_TAG, UNSET_TAG,
};
use crate::php_messages::{ThrownClass, write_call_frame};
use crate::program_settings::read_config_entry;
use crate::text_heap::{TextBlock, find_text_bytes};
use crate::value_cells::{
    BEGUN_REPORT_KIND, FATAL_KIND, FEW_ARGUMENTS_KIND, STOP_PLACE_MARK, USER_CALL_MARK, UserCall, ValueCell, allocate_uncounted, append_frame_text, split_marked_frames,
    find_stop_kind, keep_message as keep_program_message, release_uncounted, view_cell, write_failure, write_message, write_stop, MessageWriter,
};
use crate::value_types::CallRule;
use crate::value_rules::{
    ARRAY_CALL_FUNCTION, EVAL_FUNCTION_BASE, FindKind, MAX_CALLBACK_DEPTH, STACK_LIMIT_MESSAGE, USER_CALLBACK_START, ValueView,
    check_exhausted_message,
};

/// Writes a message.
pub type WriteText<'text> = &'text dyn Fn(&mut dyn Write) -> core::fmt::Result;

/// What an extension has in the program's memory, all zeros when a request
/// starts ([`crate::native_layout::EXTENSION_PLACE_SIZE`] bytes).
#[repr(C)]
pub struct PlaceData {
    /// What it keeps for the request; null until it does.
    state_address: *mut u8,
    /// The values of its settings; null until one is read.
    setting_values: *mut SettingValue,
}

const _: () = assert!(size_of::<PlaceData>() == crate::native_layout::EXTENSION_PLACE_SIZE as usize);

/// The value of a setting now: a null address for none.
#[repr(C)]
struct SettingValue {
    value_start: *const u8,
    value_length: u64,
    /// The block of a value the script gave; null for the start's.
    changed_block: *mut TextBlock,
}

/// What the program's code leaves on the stack around a call of a function
/// that calls the script, for a stack trace to find that call
/// (`stop_reports.rs`): laid out as the start of a frame of the program,
/// with the values in a list.
#[repr(C)]
pub struct CallTrace {
    /// The address in the program's code the call goes back to.
    return_address: u64,
    /// The frame of the code that calls.
    caller_frame: u64,
    /// How many values the call gives.
    given_count: u64,
    unused_word: u64,
    /// Where their cells are, after 32 bytes nobody reads.
    value_list: *const ValueCell,
    /// [`STORE_TAG`].
    list_tag: u64,
}

const _: () = assert!(size_of::<CallTrace>() == crate::native_layout::CALL_TRACE_SIZE as usize);

/// The bytes before the cells of a list of a call's values.
const LIST_HEAD_SIZE: usize = 32;

/// Whether the script may still hold a string of this many bytes: the
/// heap says so itself.
pub fn has_text_room(_text_length: usize) -> bool {
    true
}

/// Keeps a message of PHP's for the call's place in the script.
///
/// # Safety
/// `call_place` is that of the call that runs, as for each function here.
pub unsafe fn keep_message(_call_place: *mut PlaceData, error_level: i64, write_text: WriteText<'_>) {
    keep_program_message(error_level, |message_writer| write_text(message_writer));
}

/// Writes an error of PHP's that ends the script; its length.
///
/// # Safety
/// As [`keep_message`].
pub unsafe fn stop_call(
    _call_place: *mut PlaceData,
    thrown_class: Option<ThrownClass>,
    write_text: WriteText<'_>,
) -> u64 {
    write_stop(find_stop_kind(thrown_class), |message_writer| write_text(message_writer))
}

/// Writes that the script passed its memory limit.
///
/// # Safety
/// As [`keep_message`].
pub unsafe fn stop_memory(_call_place: *mut PlaceData) -> u64 {
    write_failure(crate::script_memory::find_text_failure())
}

/// In the number of a stop: its message has its frames.
const HAS_FRAMES_FLAG: u64 = 1 << 63;

/// The end of a call that stops the script: its frame goes with the error.
///
/// # Safety
/// As [`keep_message`].
pub unsafe fn finish_stop(host_call: &HostCall<'_>, stop_number: u64) -> RawValue {
    let message_length = if stop_number & HAS_FRAMES_FLAG != 0 {
        stop_number & !HAS_FRAMES_FLAG
    } else {
        append_frame_text(stop_number, &mut |frame_writer| host_call.write_frame(frame_writer))
    };
    create_failed_value(message_length)
}

/// What a call that failed gives, as the program's code takes it.
pub fn create_failed_value(message_length: u64) -> RawValue {
    RawValue(
        MaybeUninit::new(message_length),
        MaybeUninit::new(u64::from(FAILED_CALL_TAG)),
    )
}

/// What the extension keeps for the request: the program's memory goes
/// when the request ends, with all it holds, so nothing is let go of.
///
/// # Safety
/// As [`keep_message`].
pub unsafe fn open_state(
    call_place: *mut PlaceData,
    state_size: usize,
    _drop_state: DropState,
) -> Option<(NonNull<u8>, bool)> {
    // Safety: the caller's promise.
    let call_place = unsafe { &mut *call_place };
    if let Some(state_address) = NonNull::new(call_place.state_address) {
        return Some((state_address, false));
    }
    let state_address = NonNull::new(allocate_bytes(state_size.max(1)))?;
    call_place.state_address = state_address.as_ptr();
    Some((state_address, true))
}

/// The extension's settings now, read the first time from what the program
/// was compiled with; `None` with no memory for them.
///
/// # Safety
/// As [`keep_message`].
unsafe fn find_setting_values(call_place: *mut PlaceData) -> Option<&'static mut [SettingValue]> {
    const SETTING_COUNT: usize = ExtensionEntry::SETTING_ITEMS.len();
    // Safety: the caller's promise; the block below holds a value for each
    // setting, written before it is read, and stays.
    unsafe {
        let call_place = &mut *call_place;
        if call_place.setting_values.is_null() {
            let value_block =
                allocate_uncounted((SETTING_COUNT * size_of::<SettingValue>()) as u64);
            if value_block.is_null() {
                return None;
            }
            let setting_values = find_text_bytes(value_block) as *mut SettingValue;
            for setting_index in 0..SETTING_COUNT {
                setting_values
                    .add(setting_index)
                    .write(create_start_value(setting_index));
            }
            call_place.setting_values = setting_values;
        }
        Some(core::slice::from_raw_parts_mut(call_place.setting_values, SETTING_COUNT))
    }
}

/// The value a setting starts with: the last one of the configuration that
/// it takes, or its own.
fn create_start_value(setting_index: usize) -> SettingValue {
    let setting_item = &ExtensionEntry::SETTING_ITEMS[setting_index];
    let start_value = read_config_entry(setting_item.setting_name.as_bytes())
        .filter(|entry_value| setting_item.takes_value(entry_value))
        .or(setting_item.default_value);
    SettingValue {
        value_start: start_value.map_or(core::ptr::null(), |start_bytes| start_bytes.as_ptr()),
        value_length: start_value.map_or(0, |start_bytes| start_bytes.len() as u64),
        changed_block: core::ptr::null_mut(),
    }
}

/// The value of a setting now.
///
/// # Safety
/// As [`keep_message`]; the value stays until the setting changes.
pub unsafe fn read_setting(
    call_place: *mut PlaceData,
    setting_index: usize,
) -> Option<&'static [u8]> {
    // Safety: the caller's promise.
    let setting_value = match unsafe { find_setting_values(call_place) } {
        Some(setting_values) => &setting_values[setting_index],
        // With no memory left the script stops at what it does next.
        None => return ExtensionEntry::SETTING_ITEMS[setting_index].default_value,
    };
    // Safety: the bytes stay as long as the value is the setting's.
    (!setting_value.value_start.is_null()).then(|| unsafe {
        core::slice::from_raw_parts(setting_value.value_start, setting_value.value_length as usize)
    })
}

/// Gives a setting a new value, or (`None`) the one it started with;
/// `false` with no memory for it.
///
/// # Safety
/// As [`keep_message`].
pub unsafe fn write_setting(
    call_place: *mut PlaceData,
    setting_index: usize,
    value_bytes: Option<&[u8]>,
) -> bool {
    // Safety: the caller's promise.
    let Some(setting_values) = (unsafe { find_setting_values(call_place) }) else {
        return false;
    };
    let new_value = match value_bytes {
        None => create_start_value(setting_index),
        Some(value_bytes) => {
            let value_block = allocate_uncounted(value_bytes.len() as u64);
            if value_block.is_null() {
                return false;
            }
            // Safety: the block has as many bytes.
            unsafe {
                let value_start = find_text_bytes(value_block);
                core::ptr::copy_nonoverlapping(value_bytes.as_ptr(), value_start, value_bytes.len());
                SettingValue {
                    value_start,
                    value_length: value_bytes.len() as u64,
                    changed_block: value_block,
                }
            }
        }
    };
    let old_value = core::mem::replace(&mut setting_values[setting_index], new_value);
    if !old_value.changed_block.is_null() {
        // Safety: the setting's own block, which it no longer has.
        unsafe { release_uncounted(old_value.changed_block) };
    }
    true
}

/// The message at [`MESSAGE_ADDRESS`], copied: a new one may be written
/// over it.
struct CopiedMessage {
    message_block: *mut TextBlock,
    message_length: usize,
}

impl CopiedMessage {
    fn create_copy(message_length: u64) -> Option<CopiedMessage> {
        let message_block = allocate_uncounted(message_length);
        if message_block.is_null() {
            return None;
        }
        // Safety: the message has its address there, and the block has as
        // many bytes.
        unsafe {
            core::ptr::copy_nonoverlapping(
                *(MESSAGE_ADDRESS as *const u64) as *const u8,
                find_text_bytes(message_block),
                message_length as usize,
            );
        }
        Some(CopiedMessage {
            message_block,
            message_length: message_length as usize,
        })
    }

    /// The byte of its kind, and the bytes after it.
    fn view_parts(&self) -> (u8, &[u8]) {
        // Safety: the block holds the message, at least its kind.
        let message_bytes = unsafe {
            core::slice::from_raw_parts(find_text_bytes(self.message_block), self.message_length)
        };
        (message_bytes[0], &message_bytes[1..])
    }
}

impl Drop for CopiedMessage {
    fn drop(&mut self) {
        // Safety: the copy's own block.
        unsafe { release_uncounted(self.message_block) };
    }
}

/// The number of the function a value names, or the length of PHP's
/// error, whose text starts as `write_start` writes it.
///
/// # Safety
/// As [`keep_message`].
pub unsafe fn find_callable(
    _call_place: *mut PlaceData,
    value_view: ValueView<'_>,
    write_start: WriteText<'_>,
) -> Result<i64, u64> {
    let extension_table = find_extension_table();
    let name_value = create_viewed_value(value_view);
    // Safety: the program wrote its table, which has these when it carries
    // a function that calls the script; the value lives until the end of
    // this function.
    let found_pair = unsafe {
        (extension_table.find_routine)(
            name_value.find_cell(),
            extension_table.function_table,
            extension_table.switch_base,
            FindKind::UserCall as u64,
        )
    };
    let message_length = found_pair.first_number;
    if message_length == 0 {
        return Ok(found_pair.second_number as i64);
    }
    let Some(copied_message) = CopiedMessage::create_copy(message_length) else {
        return Err(message_length);
    };
    let (stop_kind, message_rest) = copied_message.view_parts();
    let Some(reason_text) = message_rest.strip_prefix(USER_CALLBACK_START.as_bytes()) else {
        return Err(message_length | HAS_FRAMES_FLAG);
    };
    // The frame of `call_user_func` isn't this call's.
    let reason_length = reason_text
        .iter()
        .rposition(|&reason_byte| reason_byte == 0)
        .unwrap_or(reason_text.len());
    Err(write_stop(stop_kind, |message_writer| {
        write_start(message_writer)?;
        message_writer.write_bytes(&reason_text[..reason_length])
    }))
}

/// A value of the script's from a view of it.
fn create_viewed_value(value_view: ValueView<'_>) -> ItemValue {
    match value_view {
        ValueView::NullValue => ItemValue::NULL_VALUE,
        ValueView::BooleanValue(boolean_value) => ItemValue::create_boolean(boolean_value),
        ValueView::IntegerNumber(integer_value) => {
            ItemValue::create_number(crate::value_rules::NumberValue::IntegerNumber(integer_value))
        }
        ValueView::FloatNumber(float_value) => {
            ItemValue::create_number(crate::value_rules::NumberValue::FloatNumber(float_value))
        }
        ValueView::TextBytes(text_bytes) => ItemValue::create_filled(text_bytes.len(), |new_bytes| {
            new_bytes.copy_from_slice(text_bytes);
            text_bytes.len()
        })
        .unwrap_or(ItemValue::NULL_VALUE),
        ValueView::ArrayItems(array_view) => ItemValue::create_array(array_view.share_array()),
        ValueView::ClosureItem(closure_view) => ItemValue::create_closure(closure_view.share_closure()),
    }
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
    let depth_field = CALLBACK_DEPTH_ADDRESS as *mut u64;
    // Safety: the field is the program's, for the extensions alone.
    if unsafe { *depth_field } >= u64::from(MAX_CALLBACK_DEPTH) {
        return Err(write_stop(find_stop_kind(Some(ThrownClass::Error)), |message_writer| {
            message_writer.write_bytes(STACK_LIMIT_MESSAGE.as_bytes())
        }));
    }
    let value_count = host_call.count_values();
    // The values as a stack trace shows them, which the call keeps: copied
    // with no use of their own.
    let cell_count = value_count + LIST_HEAD_SIZE / CELL_SIZE as usize;
    let shown_block = allocate_uncounted(cell_count as u64 * u64::from(CELL_SIZE));
    if shown_block.is_null() {
        // Safety: the caller's promise.
        return Err(unsafe { stop_memory(host_call.call_place) });
    }
    // Safety: the block has room for as many cells; the call's values stay
    // while it runs, and so does what the program's code left for the
    // trace. The values handed over are let go of below, once.
    unsafe {
        let shown_cells = find_text_bytes(shown_block) as *mut ValueCell;
        let first_cell = shown_cells.add(LIST_HEAD_SIZE / CELL_SIZE as usize);
        for value_index in 0..value_count {
            core::ptr::copy_nonoverlapping(
                host_call.find_value(value_index).find_cell(),
                first_cell.add(value_index),
                1,
            );
        }
        let call_trace = &mut *host_call.find_trace();
        call_trace.given_count = value_count as u64;
        call_trace.value_list = shown_cells;
        call_trace.list_tag = u64::from(STORE_TAG);
        // The messages given so far come before what the function prints.
        if *(PENDING_ADDRESS as *const u64) != 0
            && let Some(caller_place) = find_caller_place(call_trace).or_else(|| {
                let eval_spot = *(EVAL_SPOT_ADDRESS as *const u64) as *const u8;
                (!eval_spot.is_null()).then_some(eval_spot)
            })
        {
            let message_length =
                (find_extension_table().print_routine)(caller_place, call_trace.caller_frame);
            if message_length != 0 {
                release_uncounted(shown_block);
                return Err(message_length | HAS_FRAMES_FLAG);
            }
        }
        let call_routine: HandlerCallRoutine =
            core::mem::transmute(*(HANDLER_CALL_ADDRESS as *const u64));
        // PHP itself makes the call: its rules for types are the loose ones.
        let rule_field = CALL_RULE_ADDRESS as *mut u64;
        let saved_rule = rule_field.replace(CallRule::InternalCall as u64);
        // The calls inside have places of their own.
        let spot_field = EVAL_SPOT_ADDRESS as *mut u64;
        let saved_spot = spot_field.replace(0);
        *depth_field += 1;
        let message_length = call_routine(
            function_number,
            argument_values.as_ptr() as *const ValueCell,
            argument_values.len() as u64,
            // `[internal function]` made the call.
            core::ptr::null(),
            &raw const call_trace.given_count as u64,
        );
        *depth_field -= 1;
        *rule_field = saved_rule;
        *spot_field = saved_spot;
        for raw_value in argument_values {
            drop(take_raw_value(core::mem::replace(
                raw_value,
                create_raw_value(ItemValue::NULL_VALUE),
            )));
        }
        release_uncounted(shown_block);
        if message_length != 0 {
            // One of PHP's functions, not of the script's.
            let is_internal = function_number < 0
                || function_number < EVAL_FUNCTION_BASE
                    && function_number as u64 >= find_extension_table().script_count;
            return Err(mark_internal_call(host_call, message_length, is_internal));
        }
        let return_cell = RETURN_CELL_ADDRESS as *mut ValueCell;
        let given_value = ItemValue::take_cell(core::ptr::read(return_cell));
        (*return_cell).cell_tag = u64::from(UNSET_TAG);
        Ok(create_raw_value(given_value))
    }
}

/// The record of the place in the script a call is made at; `None` for one
/// code from `eval` or `[internal function]` makes.
///
/// # Safety
/// The program's code left the trace on its stack.
unsafe fn find_caller_place(call_trace: &CallTrace) -> Option<*const u8> {
    // Safety: the records are those the program's table names; an entrance
    // of calls by name has the call it is for above the trace.
    unsafe {
        let (call_kind, call_record) = find_call_place(call_trace.return_address)?;
        let place_record = match call_kind {
            CALL_KIND => *(call_record as *const u64) as *const u8,
            ENTRANCE_KIND => {
                let frame_size = u64::from(*(call_record.add(16) as *const u32));
                let outer_address = &raw const call_trace.given_count as u64 + frame_size + 8;
                match find_call_place(*(outer_address as *const u64))? {
                    (FOUND_KIND, found_record) => (*(found_record as *const FoundRecord)).place_record,
                    (NAMED_KIND, found_place) => found_place,
                    _ => return None,
                }
            }
            _ => return None,
        };
        (!place_record.is_null()).then_some(place_record)
    }
}

/// Writes a call as a stack trace shows it.
type WriteFrame<'frame> = &'frame dyn Fn(&mut MessageWriter) -> core::fmt::Result;

/// The message of a function that couldn't be called, with this call's
/// frame after its own: `[internal function]` called it.
#[cold]
fn mark_internal_call(host_call: &HostCall<'_>, message_length: u64, is_internal: bool) -> u64 {
    add_outer_frame(message_length, is_internal, &|message_writer| host_call.write_frame(message_writer))
        | HAS_FRAMES_FLAG
}

/// What a call that `call_user_func` or `call_user_func_array` made gives:
/// with its frame when it failed.
///
/// # Safety
/// The cells of `user_call` hold the values of that call.
pub unsafe fn add_user_call(given_value: RawValue, user_call: UserCall) -> RawValue {
    // Safety: a call gives both words.
    let (message_length, value_tag) =
        unsafe { (given_value.0.assume_init(), given_value.1.assume_init()) };
    if value_tag as u8 != FAILED_CALL_TAG {
        return given_value;
    }
    create_failed_value(add_outer_frame(message_length, true, &|message_writer| {
        // Safety: the caller's promise.
        let user_views = (0..user_call.value_count as usize)
            .map(|cell_index| unsafe { view_cell(user_call.first_cell.add(cell_index) as *const ValueCell) });
        let own_name: &[u8] = if user_call.function_number == ARRAY_CALL_FUNCTION {
            b"call_user_func_array"
        } else {
            b"call_user_func"
        };
        write_call_frame(own_name, user_views, message_writer)
    }))
}

/// Adds to the message of a call that failed the frame of the call that
/// made it: the frame it has then starts and ends with [`USER_CALL_MARK`]
/// (`stop_reports.rs`), and has no place. With no memory left, PHP shows
/// only the outer one when the inner one is of a function of its own
/// (`is_internal`).
#[cold]
fn add_outer_frame(message_length: u64, is_internal: bool, write_outer: WriteFrame<'_>) -> u64 {
    let Some(copied_message) = CopiedMessage::create_copy(message_length) else {
        return message_length;
    };
    let (stop_kind, message_rest) = copied_message.view_parts();
    if stop_kind == BEGUN_REPORT_KIND {
        return add_begun_frame(message_rest, write_outer).unwrap_or(message_length);
    }
    // Of too few values, the place's address ends the message.
    let tail_length = if stop_kind == FEW_ARGUMENTS_KIND { 9 } else { 0 };
    let (head_bytes, tail_bytes) =
        message_rest.split_at(message_rest.len().saturating_sub(tail_length));
    let Some(frame_offset) = head_bytes.iter().rposition(|&message_byte| message_byte == 0) else {
        return message_length;
    };
    let (text_bytes, frame_bytes) = (&head_bytes[..frame_offset], &head_bytes[frame_offset + 1..]);
    let (marked_frames, frame_bytes) = split_marked_frames(frame_bytes);
    if is_internal && stop_kind == FATAL_KIND && check_exhausted_message(text_bytes) {
        return write_stop(stop_kind, |message_writer| {
            message_writer.write_bytes(text_bytes)?;
            message_writer.write_bytes(&[0])?;
            write_outer(message_writer)
        });
    }
    let (text_head, text_tail) = if stop_kind == FEW_ARGUMENTS_KIND {
        split_place_words(text_bytes)
    } else {
        (text_bytes, &[][..])
    };
    write_stop(stop_kind, |message_writer| {
        message_writer.write_bytes(text_head)?;
        message_writer.write_bytes(text_tail)?;
        message_writer.write_bytes(&[0])?;
        message_writer.write_bytes(marked_frames)?;
        message_writer.write_bytes(&[USER_CALL_MARK])?;
        message_writer.write_bytes(frame_bytes)?;
        message_writer.write_bytes(&[USER_CALL_MARK])?;
        write_outer(message_writer)?;
        message_writer.write_bytes(tail_bytes)
    })
}

/// As [`add_outer_frame`], for a report the piece for `eval` began, whose
/// address and length the message gives.
fn add_begun_frame(message_rest: &[u8], write_outer: WriteFrame<'_>) -> Option<u64> {
    let (address_bytes, length_bytes) = message_rest.split_first_chunk::<8>()?;
    let length_bytes = length_bytes.first_chunk::<8>()?;
    // Safety: the piece for `eval` leaked these bytes for the report.
    let report_bytes = unsafe {
        core::slice::from_raw_parts(
            u64::from_le_bytes(*address_bytes) as *const u8,
            u64::from_le_bytes(*length_bytes) as usize,
        )
    };
    let frame_offset = report_bytes.iter().rposition(|&report_byte| report_byte == 0)?;
    let frame_bytes = report_bytes[frame_offset + 1..].strip_prefix(&[PLACE_FRAME_MARK])?;
    let (report_head, report_tail) = split_place_words(&report_bytes[..=frame_offset]);
    let marked_length = write_message(|message_writer| {
        message_writer.write_bytes(report_head)?;
        message_writer.write_bytes(report_tail)?;
        message_writer.write_bytes(b"[internal function]: ")?;
        message_writer.write_bytes(frame_bytes)?;
        message_writer.write_bytes(&[0, PLACE_FRAME_MARK])?;
        write_outer(message_writer)
    });
    // It stays: the script ends with it.
    let marked_report = core::mem::ManuallyDrop::new(CopiedMessage::create_copy(marked_length)?);
    // Safety: the block has the report's bytes.
    let report_start = unsafe { find_text_bytes(marked_report.message_block) } as u64;
    Some(write_stop(BEGUN_REPORT_KIND, |message_writer| {
        message_writer.write_bytes(&report_start.to_le_bytes())?;
        message_writer.write_bytes(&marked_length.to_le_bytes())
    }))
}

/// The text of an error of too few values, without the place of the call:
/// PHP gives none for a call it makes itself.
fn split_place_words(text_bytes: &[u8]) -> (&[u8], &[u8]) {
    const PLACE_WORDS: [u8; 5] = [b' ', b'i', b'n', b' ', STOP_PLACE_MARK];
    text_bytes
        .windows(PLACE_WORDS.len())
        .position(|text_window| text_window == PLACE_WORDS)
        .map_or((text_bytes, &[]), |words_offset| {
            (
                &text_bytes[..words_offset],
                &text_bytes[words_offset + PLACE_WORDS.len()..],
            )
        })
}

/// What starts a frame whose place the compiled code gives, in a report
/// the piece for `eval` began (`runtime/eval_glue.rs`).
const PLACE_FRAME_MARK: u8 = 3;

/// The extensions nphp has.
///
/// # Safety
/// As [`keep_message`].
pub unsafe fn list_extensions(_call_place: *mut PlaceData) -> &'static [LoadedExtension] {
    crate::loaded_extensions::LOADED_EXTENSIONS
}
