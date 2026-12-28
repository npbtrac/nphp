//! The piece of a compiled program's runtime for one extension (epic 34,
//! story 1; dev-docs/10-extensions.md): `build.rs` builds this file once
//! for each of `extensions.txt`, with the extension's library as
//! `piece_extension`, at an address of its own. A program carries the
//! pieces of the extensions it can use, and no other.

#![no_std]

#[path = "../src/native_layout.rs"]
#[allow(dead_code)]
mod native_layout;
#[path = "../src/name_lists.rs"]
#[allow(dead_code)]
mod name_lists;
#[path = "text_heap.rs"]
#[allow(dead_code)]
mod text_heap;
#[path = "../src/value_rules.rs"]
#[allow(dead_code)]
mod value_rules;
#[path = "../src/value_types.rs"]
#[allow(dead_code)]
mod value_types;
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
#[path = "../src/key_texts.rs"]
#[allow(dead_code)]
mod key_texts;
#[path = "../src/name_hasher.rs"]
#[allow(dead_code)]
mod name_hasher;
#[path = "named_calls.rs"]
#[allow(dead_code)]
mod named_calls;
#[path = "value_cells.rs"]
#[allow(dead_code)]
mod value_cells;
#[path = "runtime_support.rs"]
mod runtime_support;
#[path = "call_places.rs"]
#[allow(dead_code)]
mod call_places;
#[path = "../src/loaded_extensions.rs"]
mod loaded_extensions;
#[path = "extension_place.rs"]
mod extension_place;
#[path = "../src/extension_calls.rs"]
mod extension_calls;

use nphp_extension::engine_side::RawValue;
use nphp_extension::{ConstantValue, Extension};
use piece_extension::ExtensionEntry;

use crate::array_items::ItemValue;
use crate::extension_calls::{FunctionTable, ShortRoutine, call_listed};
use crate::extension_links::{ITEM_DONE, ITEM_REFUSED, ItemRequest, NO_ITEM, NO_MEMORY};
use crate::extension_place::{CallTrace, PlaceData};
use crate::native_layout::{
    FALSE_TAG, FLOAT_TAG, INTEGER_TAG, NULL_TAG, TEXT_TAG, TRUE_TAG, USER_CALL_ADDRESS, USER_CALL_FLAG,
};
use crate::value_cells::{UserCall, ValueCell, allocate_uncounted, release_uncounted};

const FUNCTION_COUNT: usize = ExtensionEntry::FUNCTION_ITEMS.len();

/// The short entry of each function, or 0: nphp reads them here, and
/// writes a direct call of the entry in a program.
#[unsafe(no_mangle)]
pub static NPHP_SHORT_ENTRIES: [Option<ShortRoutine>; FUNCTION_COUNT] = {
    let mut short_entries = [None; FUNCTION_COUNT];
    let mut function_index = 0;
    while function_index < FUNCTION_COUNT {
        if let Some(function_facts) =
            FunctionTable::<ExtensionEntry>::PLACE_ITEMS[function_index]
        {
            short_entries[function_index] = function_facts.short_routine;
        }
        function_index += 1;
    }
    short_entries
};

/// How many values a call has without asking for memory for their places.
const FEW_VALUES: usize = 16;

/// A call of the function `function_index` with the values one after the
/// other at `first_cell` ([`extension_calls::ListedRoutine`]).
///
/// # Safety
/// The values stay while it runs, as many as `call_facts` says;
/// `call_place` is the extension's in the program's memory, and
/// `call_trace` null, or on the stack for a function that calls the
/// script.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_extension_slots(
    function_index: u64,
    first_cell: *const ItemValue,
    call_facts: u64,
    call_place: *mut PlaceData,
    call_trace: *mut CallTrace,
) -> RawValue {
    let value_count = call_facts as u32 as usize;
    // Read before the function can call another that way.
    let user_call = (call_facts & USER_CALL_FLAG != 0)
        // Safety: the piece for names wrote it for this call.
        .then(|| unsafe { *(USER_CALL_ADDRESS as *const UserCall) });
    let mut few_places = [core::ptr::null::<ItemValue>(); FEW_VALUES];
    let mut place_block = core::ptr::null_mut();
    let cell_list = if value_count <= FEW_VALUES {
        few_places.as_mut_ptr()
    } else {
        place_block = allocate_uncounted(8 * value_count as u64);
        if place_block.is_null() {
            // Safety: the call's own place; the frame isn't known with no
            // memory, and PHP's message has none either then.
            return unsafe {
                extension_place::create_failed_value(extension_place::stop_memory(call_place))
            };
        }
        // Safety: the block has as many places.
        unsafe { text_heap::find_text_bytes(place_block) as *mut *const ItemValue }
    };
    // Safety: the list has a place for each value, and the values are the
    // caller's.
    unsafe {
        for value_index in 0..value_count {
            *cell_list.add(value_index) = first_cell.add(value_index);
        }
        let given_value = call_listed::<ExtensionEntry>(
            function_index,
            cell_list,
            call_facts,
            call_place,
            call_trace,
        );
        if !place_block.is_null() {
            release_uncounted(place_block);
        }
        match user_call {
            Some(user_call) => extension_place::add_user_call(given_value, user_call),
            None => given_value,
        }
    }
}

/// Finds a setting or a constant of the extension by its name
/// ([`extension_links::ItemRoutine`]).
///
/// # Safety
/// The name's bytes and the request are the caller's, and `call_place` is
/// the extension's in the program's memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_ask_extension(
    action_number: u64,
    name_start: *const u8,
    name_length: u64,
    item_request: *mut ItemRequest,
    call_place: *mut PlaceData,
) -> u64 {
    use crate::extension_links::ItemAction;
    // Safety: the caller's promise.
    let (item_name, item_request) = unsafe {
        (
            core::slice::from_raw_parts(name_start, name_length as usize),
            &mut *item_request,
        )
    };
    if action_number == ItemAction::ReadConstant as u64 {
        let Some(constant_item) = ExtensionEntry::CONSTANT_ITEMS
            .iter()
            .find(|constant_item| constant_item.constant_name.as_bytes() == item_name)
        else {
            return NO_ITEM;
        };
        let (value_tag, value_payload) = match constant_item.constant_value {
            ConstantValue::NullValue => (NULL_TAG, 0),
            ConstantValue::BooleanValue(false) => (FALSE_TAG, 0),
            ConstantValue::BooleanValue(true) => (TRUE_TAG, 0),
            ConstantValue::IntegerNumber(integer_value) => (INTEGER_TAG, integer_value as u64),
            ConstantValue::FloatNumber(float_value) => (FLOAT_TAG, float_value.to_bits()),
            ConstantValue::TextBytes(text_bytes) => {
                item_request.value_start = text_bytes.as_ptr();
                item_request.value_length = text_bytes.len() as u64;
                (TEXT_TAG, 0)
            }
        };
        item_request.value_tag = u64::from(value_tag);
        item_request.value_payload = value_payload;
        return ITEM_DONE;
    }
    let Some(setting_index) = ExtensionEntry::SETTING_ITEMS
        .iter()
        .position(|setting_item| setting_item.setting_name.as_bytes() == item_name)
    else {
        return NO_ITEM;
    };
    // Safety: the caller's promise: the request has the new value's bytes.
    unsafe {
        if action_number == ItemAction::ReadSetting as u64 {
            let setting_value = extension_place::read_setting(call_place, setting_index);
            item_request.value_start =
                setting_value.map_or(core::ptr::null(), |value_bytes| value_bytes.as_ptr());
            item_request.value_length =
                setting_value.map_or(0, |value_bytes| value_bytes.len() as u64);
            return ITEM_DONE;
        }
        let value_bytes = item_request
            .view_value()
            .filter(|_| action_number == ItemAction::ChangeSetting as u64);
        if let Some(value_bytes) = value_bytes
            && !ExtensionEntry::SETTING_ITEMS[setting_index].takes_script_value(value_bytes)
        {
            return ITEM_REFUSED;
        }
        if extension_place::write_setting(call_place, setting_index, value_bytes) {
            ITEM_DONE
        } else {
            NO_MEMORY
        }
    }
}

const _: () = assert!(size_of::<ItemValue>() == size_of::<ValueCell>());
