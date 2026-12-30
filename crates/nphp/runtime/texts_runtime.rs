//! The runtime's piece for PHP's functions that print a value or make a
//! string from a format (epic 20, story 2): `src/text_functions.rs`, built
//! with no standard library, which `build.rs` compiles and links at
//! [`native_layout::TEXTS_RUNTIME_ADDRESS`]. Only a program whose script
//! can call one of them carries it, as it does the piece for arrays
//! (`arrays_runtime.rs`).
//!
//! The compiled code gives the addresses of a call's values, wherever they
//! are ([`nphp_call_text`]). A call with more of them, or by name, has its
//! values one after the other ([`nphp_call_text_list`]): the program puts
//! that routine's address in `TEXT_CALL_FIELD` when it starts.

#![no_std]

#[path = "../src/name_lists.rs"]
#[allow(dead_code)]
mod name_lists;
#[path = "../src/native_layout.rs"]
#[allow(dead_code)]
mod native_layout;
#[path = "text_heap.rs"]
#[allow(dead_code)]
mod text_heap;
#[path = "../src/value_rules.rs"]
#[allow(dead_code)]
mod value_rules;
#[path = "../src/value_types.rs"]
#[allow(dead_code)]
mod value_types;
#[path = "../src/float_functions.rs"]
#[allow(dead_code)]
mod float_functions;
#[path = "../src/number_functions.rs"]
#[allow(dead_code)]
mod number_functions;
#[path = "../src/type_functions.rs"]
#[allow(dead_code)]
mod type_functions;
#[path = "../src/own_arguments.rs"]
#[allow(dead_code)]
mod own_arguments;
#[path = "../src/text_changes.rs"]
mod text_changes;
#[path = "../src/text_codes.rs"]
mod text_codes;
#[path = "../src/text_formats.rs"]
mod text_formats;
#[path = "../src/text_functions.rs"]
#[allow(dead_code)]
mod text_functions;
#[path = "../src/text_lists.rs"]
mod text_lists;
#[path = "../src/text_maker.rs"]
mod text_maker;
#[path = "../src/text_parts.rs"]
#[allow(dead_code)]
mod text_parts;
#[path = "../src/text_scans.rs"]
mod text_scans;
#[path = "../src/text_searches.rs"]
mod text_searches;
#[path = "../src/quick_texts.rs"]
mod quick_texts;
#[path = "../src/value_printers.rs"]
mod value_printers;
#[path = "../src/seeded_source.rs"]
#[allow(dead_code)]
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
#[path = "../src/key_texts.rs"]
#[allow(dead_code)]
mod key_texts;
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
#[path = "../src/name_hasher.rs"]
#[allow(dead_code)]
mod name_hasher;
#[path = "value_cells.rs"]
#[allow(dead_code)]
mod value_cells;
#[path = "number_cells.rs"]
#[allow(dead_code)]
mod number_cells;
#[path = "text_cells.rs"]
mod text_cells;
#[path = "runtime_support.rs"]
mod runtime_support;

use crate::array_blocks::ArrayValue;
use array_items::{ItemValue, KeyBlock};
use native_layout::{
    CALL_RULE_ADDRESS, CAST_PART_FACT, FAILED_CALL_TAG, LOOSE_PART_FACT, STRICT_CALL_FACT,
    TARGET_CELL_SHIFT, TEXT_TAG, UNSET_TAG,
};
use number_cells::NumberPair;
use own_arguments::OwnCall;
use quick_texts::call_quick_text;
use text_cells::{call_text_cells, give_item};
use text_heap::TextBlock;
use text_maker::{TextPlace, fill_short_text};
use text_parts::run_part_quickly;
use value_cells::{ValueCell, find_heap_state, read_tag, view_cell};
use value_rules::ValueView;
use value_types::CallRule;

/// A function that prints or formats, by its number, with the addresses of
/// its values: gives the value's payload and its tag (what is in memory has
/// one use more), or the length of a message and `FAILED_CALL_TAG`.
/// `call_facts` has the count of values in its lowest byte, and
/// [`STRICT_CALL_FACT`].
///
/// # Safety
/// The first `call_facts & 0xFF` addresses are of cells with values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_text(
    first_cell: *const ValueCell,
    second_cell: *const ValueCell,
    third_cell: *const ValueCell,
    fourth_cell: *const ValueCell,
    function_number: i64,
    call_facts: u64,
) -> NumberPair {
    let argument_cells = [first_cell, second_cell, third_cell, fourth_cell];
    let text_call = OwnCall {
        function_number,
        argument_count: (call_facts & 0xFF) as u32,
        is_strict: call_facts & STRICT_CALL_FACT != 0,
    };
    // Safety: a function reads only the values it got.
    let read_argument =
        |argument_index: u32| unsafe { view_cell(argument_cells[argument_index as usize % 4]) };
    let make_text = |made_bytes: &[u8]| KeyBlock::copy_bytes(made_bytes).map(ItemValue::create_text);
    match call_quick_text(text_call, read_argument, make_text) {
        Some(given_item) => give_item(given_item),
        None => call_text_cells(text_call, &read_argument),
    }
}

/// The same function with its values in cells one after the other, however
/// many there are: the call's file kept whether it has `strict_types`.
///
/// # Safety
/// `argument_count` cells with values, of the program's memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_call_text_list(
    argument_cells: *const ValueCell,
    argument_count: u64,
    function_number: i64,
) -> NumberPair {
    let text_call = OwnCall {
        function_number,
        argument_count: argument_count as u32,
        // Safety: the field is in the program's memory.
        is_strict: unsafe { *(CALL_RULE_ADDRESS as *const u64) } == CallRule::StrictCode as u64,
    };
    // Safety: a function reads only the values it got.
    call_text_cells(text_call, &|argument_index| unsafe {
        view_cell(argument_cells.add(argument_index as usize))
    })
}

/// An entry of its own for each function of `text_parts.rs`: most calls are
/// done here, with nothing to tell the functions apart.
macro_rules! create_part_entries {
    ($(extern "C" fn $entry_name:ident($function_number:ident);)*) => {
        $(
            /// As [`nphp_call_text`], of one function.
            ///
            /// # Safety
            /// As [`nphp_call_text`]'s.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $entry_name(
                first_cell: *const ValueCell,
                second_cell: *const ValueCell,
                third_cell: *const ValueCell,
                fourth_cell: *const ValueCell,
                function_number: i64,
                call_facts: u64,
            ) -> NumberPair {
                let argument_cells = [first_cell, second_cell, third_cell, fourth_cell];
                // An address of the program's memory or of its stack has 47
                // bits.
                let target_cell = (call_facts >> TARGET_CELL_SHIFT) as *mut ValueCell;
                let call_facts = u64::from(call_facts as u16);
                let given_item = run_part_quickly(
                    (value_rules::$function_number, call_facts as u8 as u32),
                    // Safety: a function reads only the values it got.
                    |argument_index| unsafe {
                        view_cell(argument_cells[argument_index as usize % 4])
                    },
                    SpareText { target_cell },
                );
                match given_item {
                    Some(given_item) => give_item(given_item),
                    // Safety: as this function's contract.
                    None => unsafe {
                        nphp_call_text(
                            first_cell,
                            second_cell,
                            third_cell,
                            fourth_cell,
                            function_number,
                            call_facts,
                        )
                    },
                }
            }
        )*
    };
}

/// A string that goes over the one in the call's target, when nothing else
/// uses that one and it has the room: it is let go of next, and a loop then
/// asks for no memory. The cell is null, or the target's, which is none of
/// the call's values: no value is in a block used once that is the
/// target's too, as a value has its own cell.
struct SpareText {
    target_cell: *mut ValueCell,
}

impl SpareText {
    /// A block for a string of `text_length` bytes; null when there is no
    /// memory for it.
    #[inline(always)]
    fn take_block(self, text_length: usize) -> *mut TextBlock {
        // Safety: the target is a cell of the program's, and one with that
        // tag holds a live block; the program's only heap state.
        unsafe {
            if !self.target_cell.is_null() && read_tag(self.target_cell) == TEXT_TAG {
                let text_block = text_heap::reuse_text(
                    find_heap_state(),
                    (*self.target_cell).cell_payload as *mut TextBlock,
                    text_length as u64,
                );
                if !text_block.is_null() {
                    // The block is the new value's now, not let go of.
                    (*self.target_cell).cell_tag = u64::from(UNSET_TAG);
                    return text_block;
                }
            }
            text_heap::allocate_text(find_heap_state(), text_length as u64)
        }
    }
}

impl TextPlace for SpareText {
    #[inline(always)]
    fn take_spare_list(self, item_count: usize) -> Option<ArrayValue> {
        // Safety: null, or a cell of the program's that no other code uses
        // while the call runs, as it is none of the call's values.
        let spare_item = unsafe { self.target_cell.cast::<ItemValue>().as_mut() }?;
        ArrayValue::take_full_list(spare_item, item_count)
    }

    #[inline(always)]
    fn copy_text(self, made_bytes: &[u8]) -> Option<ItemValue> {
        let text_block = self.take_block(made_bytes.len());
        if text_block.is_null() {
            return None;
        }
        // Safety: a block with room for them, used by nothing else.
        unsafe {
            crate::runtime_support::copy_whole_text(
                text_heap::find_text_bytes(text_block),
                made_bytes.as_ptr(),
                made_bytes.len(),
            );
            Some(ItemValue::create_text(KeyBlock::hold_block(text_block)))
        }
    }

    #[inline(always)]
    fn fill_text(
        self,
        made_length: usize,
        write_bytes: impl FnOnce(&mut [u8]),
    ) -> Option<ItemValue> {
        let text_block = self.take_block(made_length);
        if text_block.is_null() {
            return None;
        }
        // Safety: a block with room for them, used by nothing else.
        unsafe {
            write_bytes(core::slice::from_raw_parts_mut(
                text_heap::find_text_bytes(text_block),
                made_length,
            ));
            Some(ItemValue::create_text(KeyBlock::hold_block(text_block)))
        }
    }
}

/// A string that nothing but a cast or a comparison reads: used where it is
/// ([`use_part`]).
struct UsedText<'call> {
    call_facts: u64,
    other_cell: *const ValueCell,
    /// Whether it was used.
    is_used: &'call mut bool,
}

impl TextPlace for UsedText<'_> {
    #[inline(always)]
    fn copy_text(self, made_bytes: &[u8]) -> Option<ItemValue> {
        *self.is_used = true;
        use_part(
            ValueView::TextBytes(made_bytes),
            self.call_facts,
            self.other_cell,
        )
    }

    #[inline(always)]
    fn fill_text(
        self,
        made_length: usize,
        write_bytes: impl FnOnce(&mut [u8]),
    ) -> Option<ItemValue> {
        fill_short_text(made_length, write_bytes, |made_bytes| {
            self.copy_text(made_bytes)
        })
    }
}

/// What becomes of a string cut out of another when nothing but a cast or a
/// comparison reads it, a whole number: 1 or 0 for whether it is the same.
/// `None` when only the string itself will do.
#[inline(always)]
fn use_part(
    given_view: ValueView<'_>,
    call_facts: u64,
    other_cell: *const ValueCell,
) -> Option<ItemValue> {
    let ValueView::TextBytes(part_bytes) = given_view else {
        // Each string of an array changed.
        if let ValueView::ArrayItems(_) = given_view {
            return None;
        }
        // Nothing was found.
        if call_facts & CAST_PART_FACT != 0 {
            return Some(ItemValue::create_integer(0));
        }
        // Safety: the code gives a cell with a value or none in it.
        return match unsafe { view_cell(other_cell) } {
            ValueView::TextBytes(_) if call_facts & LOOSE_PART_FACT == 0 => {
                Some(ItemValue::create_integer(0))
            }
            _ => None,
        };
    };
    if call_facts & CAST_PART_FACT != 0 {
        return value_rules::read_first_digits(part_bytes).map(ItemValue::create_integer);
    }
    // Safety: as above.
    match unsafe { view_cell(other_cell) } {
        ValueView::TextBytes(other_bytes) => Some(ItemValue::create_integer(i64::from(
            part_bytes.len() == other_bytes.len()
                // Safety: both have as many bytes.
                && unsafe {
                    crate::runtime_support::is_same_text(
                        part_bytes.as_ptr(),
                        other_bytes.as_ptr(),
                        part_bytes.len(),
                    )
                },
        ))),
        _ => None,
    }
}

/// The entries of the functions that cut a string whose part is only cast
/// or compared ([`use_part`]).
macro_rules! create_used_entries {
    ($(extern "C" fn $entry_name:ident($function_number:ident);)*) => {
        $(
            /// The value of the cast or the comparison; `FAILED_CALL_TAG`
            /// when nothing was done.
            ///
            /// # Safety
            /// The first `call_facts & 0xFF` addresses are of cells with
            /// values; `other_cell` is a cell's, except for a cast.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $entry_name(
                first_cell: *const ValueCell,
                second_cell: *const ValueCell,
                third_cell: *const ValueCell,
                other_cell: *const ValueCell,
                call_facts: u64,
            ) -> NumberPair {
                // A cast has no other value: its call may have four.
                let argument_cells = [first_cell, second_cell, third_cell, other_cell];
                let mut is_used = false;
                let given_item = run_part_quickly(
                    (value_rules::$function_number, call_facts as u8 as u32),
                    // Safety: a function reads only the values it got.
                    |argument_index| unsafe {
                        view_cell(argument_cells[argument_index as usize % 4])
                    },
                    UsedText {
                        call_facts,
                        other_cell,
                        is_used: &mut is_used,
                    },
                );
                let used_item = match given_item {
                    Some(given_item) if is_used => Some(given_item),
                    Some(given_item) => use_part(given_item.view_value(), call_facts, other_cell),
                    None => None,
                };
                match used_item {
                    Some(used_item) => give_item(used_item),
                    None => NumberPair {
                        first_number: 0,
                        second_number: u64::from(FAILED_CALL_TAG),
                    },
                }
            }
        )*
    };
}

create_used_entries! {
    extern "C" fn nphp_use_cut_text(CUT_TEXT_FUNCTION);
    extern "C" fn nphp_use_cut_found(CUT_FOUND_FUNCTION);
    extern "C" fn nphp_use_cut_any_case(CUT_ANY_CASE_FUNCTION);
    extern "C" fn nphp_use_cut_last(CUT_LAST_FUNCTION);
    extern "C" fn nphp_use_cut_at_any(CUT_AT_ANY_FUNCTION);
    extern "C" fn nphp_use_trim_both(TRIM_BOTH_FUNCTION);
    extern "C" fn nphp_use_trim_start(TRIM_START_FUNCTION);
    extern "C" fn nphp_use_trim_end(TRIM_END_FUNCTION);
    extern "C" fn nphp_use_trim_end_alias(TRIM_END_ALIAS_FUNCTION);
    extern "C" fn nphp_use_replace_texts(REPLACE_TEXTS_FUNCTION);
    extern "C" fn nphp_use_pad_text(PAD_TEXT_FUNCTION);
    extern "C" fn nphp_use_lower_text(LOWER_TEXT_FUNCTION);
    extern "C" fn nphp_use_upper_text(UPPER_TEXT_FUNCTION);
}


create_part_entries! {
    extern "C" fn nphp_text_length_part(TEXT_LENGTH_FUNCTION);
    extern "C" fn nphp_cut_text_part(CUT_TEXT_FUNCTION);
    extern "C" fn nphp_find_text_part(FIND_TEXT_FUNCTION);
    extern "C" fn nphp_holds_text_part(HOLDS_TEXT_FUNCTION);
    extern "C" fn nphp_starts_text_part(STARTS_TEXT_FUNCTION);
    extern "C" fn nphp_cut_found_part(CUT_FOUND_FUNCTION);
    extern "C" fn nphp_ends_text_part(ENDS_TEXT_FUNCTION);
    extern "C" fn nphp_find_any_case_part(FIND_ANY_CASE_FUNCTION);
    extern "C" fn nphp_find_last_part(FIND_LAST_FUNCTION);
    extern "C" fn nphp_find_last_any_case_part(FIND_LAST_ANY_CASE_FUNCTION);
    extern "C" fn nphp_cut_found_alias_part(CUT_FOUND_ALIAS_FUNCTION);
    extern "C" fn nphp_cut_any_case_part(CUT_ANY_CASE_FUNCTION);
    extern "C" fn nphp_cut_last_part(CUT_LAST_FUNCTION);
    extern "C" fn nphp_compare_texts_part(COMPARE_TEXTS_FUNCTION);
    extern "C" fn nphp_compare_starts_part(COMPARE_STARTS_FUNCTION);
    extern "C" fn nphp_compare_any_case_part(COMPARE_ANY_CASE_FUNCTION);
    extern "C" fn nphp_compare_starts_any_case_part(COMPARE_STARTS_ANY_CASE_FUNCTION);
    extern "C" fn nphp_collate_part(COLLATE_FUNCTION);
    extern "C" fn nphp_compare_naturally_part(COMPARE_NATURALLY_FUNCTION);
    extern "C" fn nphp_compare_naturally_any_case_part(COMPARE_NATURALLY_ANY_CASE_FUNCTION);
    extern "C" fn nphp_compare_part_part(COMPARE_PART_FUNCTION);
    extern "C" fn nphp_count_found_part(COUNT_FOUND_FUNCTION);
    extern "C" fn nphp_replace_part_part(REPLACE_PART_FUNCTION);
    extern "C" fn nphp_count_start_in_part(COUNT_START_IN_FUNCTION);
    extern "C" fn nphp_count_start_out_part(COUNT_START_OUT_FUNCTION);
    extern "C" fn nphp_cut_at_any_part(CUT_AT_ANY_FUNCTION);
    extern "C" fn nphp_read_token_part(READ_TOKEN_FUNCTION);
    extern "C" fn nphp_count_words_part(COUNT_WORDS_FUNCTION);
    extern "C" fn nphp_count_bytes_part(COUNT_BYTES_FUNCTION);
    extern "C" fn nphp_read_byte_part(READ_BYTE_FUNCTION);
    extern "C" fn nphp_create_byte_part(CREATE_BYTE_FUNCTION);
    extern "C" fn nphp_compare_versions_part(COMPARE_VERSIONS_FUNCTION);
    extern "C" fn nphp_trim_both_part(TRIM_BOTH_FUNCTION);
    extern "C" fn nphp_join_items_part(JOIN_ITEMS_FUNCTION);
    extern "C" fn nphp_translate_text_part(TRANSLATE_TEXT_FUNCTION);
    extern "C" fn nphp_replace_texts_part(REPLACE_TEXTS_FUNCTION);
    extern "C" fn nphp_trim_start_part(TRIM_START_FUNCTION);
    extern "C" fn nphp_trim_end_part(TRIM_END_FUNCTION);
    extern "C" fn nphp_trim_end_alias_part(TRIM_END_ALIAS_FUNCTION);
    extern "C" fn nphp_replace_any_case_part(REPLACE_ANY_CASE_FUNCTION);
    extern "C" fn nphp_pad_text_part(PAD_TEXT_FUNCTION);
    extern "C" fn nphp_repeat_text_part(REPEAT_TEXT_FUNCTION);
    extern "C" fn nphp_reverse_text_part(REVERSE_TEXT_FUNCTION);
    extern "C" fn nphp_lower_text_part(LOWER_TEXT_FUNCTION);
    extern "C" fn nphp_upper_text_part(UPPER_TEXT_FUNCTION);
    extern "C" fn nphp_upper_first_part(UPPER_FIRST_FUNCTION);
    extern "C" fn nphp_lower_first_part(LOWER_FIRST_FUNCTION);
    extern "C" fn nphp_upper_words_part(UPPER_WORDS_FUNCTION);
    extern "C" fn nphp_wrap_words_part(WRAP_WORDS_FUNCTION);
    extern "C" fn nphp_break_lines_part(BREAK_LINES_FUNCTION);
    extern "C" fn nphp_split_chunks_part(SPLIT_CHUNKS_FUNCTION);
    extern "C" fn nphp_join_items_alias_part(JOIN_ITEMS_ALIAS_FUNCTION);
    extern "C" fn nphp_split_text_part(SPLIT_TEXT_FUNCTION);
    extern "C" fn nphp_list_pieces_part(LIST_PIECES_FUNCTION);
    extern "C" fn nphp_increment_text_part(INCREMENT_TEXT_FUNCTION);
    extern "C" fn nphp_decrement_text_part(DECREMENT_TEXT_FUNCTION);
    extern "C" fn nphp_count_alike_part(COUNT_ALIKE_FUNCTION);
    extern "C" fn nphp_measure_distance_part(MEASURE_DISTANCE_FUNCTION);
    extern "C" fn nphp_sound_code_part(SOUND_CODE_FUNCTION);
    extern "C" fn nphp_phone_code_part(PHONE_CODE_FUNCTION);
    extern "C" fn nphp_rotate_letters_part(ROTATE_LETTERS_FUNCTION);
    extern "C" fn nphp_shuffle_text_part(SHUFFLE_TEXT_FUNCTION);
    extern "C" fn nphp_strip_tags_part(STRIP_TAGS_FUNCTION);
    extern "C" fn nphp_reorder_hebrew_part(REORDER_HEBREW_FUNCTION);
    extern "C" fn nphp_read_fields_part(READ_FIELDS_FUNCTION);
    extern "C" fn nphp_count_replaced_part(COUNT_REPLACED_FUNCTION);
    extern "C" fn nphp_count_replaced_any_case_part(COUNT_REPLACED_ANY_CASE_FUNCTION);
    extern "C" fn nphp_measure_alike_part(MEASURE_ALIKE_FUNCTION);
}
