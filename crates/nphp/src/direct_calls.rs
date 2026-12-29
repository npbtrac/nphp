//! Calls of the functions on numbers in the loop of numbers
//! (`number_steps.rs`): each function there has a routine of its own, which
//! the step has the address of, so that a call picks no function while it
//! runs. The rules are `number_functions.rs`'s quick ones, with the
//! function's number a constant; for a value they don't know a routine
//! does nothing, and the interpreter's loop makes the call.

use super::number_steps::replace_value;
#[cfg(not(nphp_runtime))]
use super::release_given_value;
use super::step_slots::StepSlot;
use super::{ScriptValue, ValueOperand, create_number_value, write_known_number};
#[cfg(not(nphp_runtime))]
use crate::array_blocks::TableKey;
use crate::array_blocks::{ArrayKey, ArrayView};
#[cfg(not(nphp_runtime))]
use crate::array_items::lend_spare;
#[cfg(not(nphp_runtime))]
use crate::array_looks::{has_joined_key, is_number_look, look_at_numbers};
use crate::number_functions::{
    GivenNumber, NumberCall, call_quick_function, find_usual_float, has_usual_form,
};
#[cfg(not(nphp_runtime))]
use crate::quick_arrays::call_quick_array;
use crate::random_source::RandomSource;
#[cfg(not(nphp_runtime))]
use crate::script_value::{SplitValue, TextValue};
#[cfg(not(nphp_runtime))]
use crate::text_maker::TextPlace;
use crate::text_parts::{gives_new_text, run_part_quickly};
use crate::value_rules::float_power::{choose_bits, convert_whole};
use crate::value_rules::*;

/// The most values a routine takes.
pub(super) const MOST_OPERANDS: usize = 3;
/// In a [`PackedOperand`]: a number written in the script, in the other
/// 15 bits.
const NUMBER_MARK: u16 = 1 << 15;
/// In a [`PackedOperand`] of a function on arrays, which has no number in
/// itself: a slot whose value the call lets go of.
#[cfg(not(nphp_runtime))]
const MOVED_MARK: u16 = NUMBER_MARK;
/// In a [`PackedOperand`]: the index of a constant.
const CONSTANT_MARK: u16 = 1 << 14;

/// A value of a call in two bytes: a slot's, a constant's, or a small whole
/// number.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct PackedOperand(u16);

impl PackedOperand {
    /// `None` for an operand there is no room for.
    pub(super) fn pack_operand(value_operand: ValueOperand) -> Option<PackedOperand> {
        let pack_index = |item_index: u32, kind_mark: u16| {
            u16::try_from(item_index)
                .ok()
                .filter(|&packed_index| packed_index < CONSTANT_MARK)
                .map(|packed_index| PackedOperand(packed_index | kind_mark))
        };
        match value_operand {
            ValueOperand::SlotValue(slot_index) => pack_index(slot_index, 0),
            ValueOperand::ConstantItem(constant_index) => pack_index(constant_index, CONSTANT_MARK),
            ValueOperand::ConstantValue(whole_number) => {
                let packed_number = PackedOperand(whole_number as u16 | NUMBER_MARK);
                (packed_number.read_number() == whole_number).then_some(packed_number)
            }
        }
    }

    /// The same operand of a function on arrays, whose call lets go of the
    /// slot's value.
    #[cfg(not(nphp_runtime))]
    pub(super) fn mark_moved(self) -> PackedOperand {
        debug_assert!(self.find_slot().is_some());
        PackedOperand(self.0 | MOVED_MARK)
    }

    /// The slot whose value it is; `None` for a value written in the
    /// script.
    pub(super) fn find_slot(self) -> Option<StepSlot> {
        if self.0 < CONSTANT_MARK {
            StepSlot::create_slot(u32::from(self.0))
        } else {
            None
        }
    }

    /// The whole number of [`NUMBER_MARK`]: its 15 bits, with their sign.
    #[inline(always)]
    fn read_number(self) -> i64 {
        i64::from((self.0 << 1) as i16 >> 1)
    }

    /// A number as a float, and whether it is a whole one.
    #[inline(always)]
    fn view_float(
        self,
        slot_cells: &[ScriptValue],
        constant_values: &[ScriptValue],
    ) -> Option<(f64, bool)> {
        match self.view_operand::<false>(slot_cells, constant_values)? {
            ValueView::FloatNumber(float_value) => Some((float_value, false)),
            ValueView::IntegerNumber(whole_number) => Some((convert_whole(whole_number), true)),
            _ => None,
        }
    }

    /// Whether a number is a whole one, and its bits: the same steps for
    /// both kinds, as a value that is now one, now the other can't be
    /// guessed.
    #[inline(always)]
    fn view_bits(
        self,
        slot_cells: &[ScriptValue],
        constant_values: &[ScriptValue],
    ) -> Option<(bool, u64)> {
        if self.0 & NUMBER_MARK != 0 {
            return Some((true, self.read_number().cast_unsigned()));
        }
        let script_value = if self.0 & CONSTANT_MARK != 0 {
            constant_values.get(usize::from(self.0 ^ CONSTANT_MARK))?
        } else {
            slot_cells.get(usize::from(self.0))?
        };
        let is_whole = matches!(script_value, ScriptValue::IntegerNumber(_));
        if !(is_whole | matches!(script_value, ScriptValue::FloatNumber(_))) {
            return None;
        }
        let number_bits = match *script_value {
            ScriptValue::IntegerNumber(whole_number) => whole_number.cast_unsigned(),
            ScriptValue::FloatNumber(float_value) => float_value.to_bits(),
            _ => 0,
        };
        Some((is_whole, number_bits))
    }

    /// The value of a slot or of a constant, for a function on arrays.
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    fn find_value<'value>(
        self,
        slot_cells: &'value [ScriptValue],
        constant_values: &'value [ScriptValue],
    ) -> &'value ScriptValue {
        let found_value = if self.0 & CONSTANT_MARK != 0 {
            constant_values.get(usize::from(self.0 ^ CONSTANT_MARK))
        } else {
            slot_cells.get(usize::from(self.0 & !MOVED_MARK))
        };
        found_value.unwrap_or(&ScriptValue::NoValue)
    }

    /// The key of a small table it is, when it is one that needs no more
    /// than its own bytes ([`TableKey::create_key`]).
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub(super) fn find_table_key(
        self,
        slot_cells: &[ScriptValue],
        constant_values: &[ScriptValue],
        hash_seed: (u64, u64),
    ) -> Option<TableKey> {
        if self.0 & NUMBER_MARK != 0 {
            return Some(TableKey::hash_number(hash_seed, self.read_number()));
        }
        TableKey::create_key(hash_seed, self.find_value(slot_cells, constant_values))
    }

    /// A copy of a value that has no block; `None` for one that has, and
    /// for no value.
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub(super) fn split_plain(
        self,
        slot_cells: &[ScriptValue],
        constant_values: &[ScriptValue],
    ) -> Option<SplitValue> {
        if self.0 & NUMBER_MARK != 0 {
            return Some(SplitValue::create_split(ScriptValue::IntegerNumber(
                self.read_number(),
            )));
        }
        let script_value = self.find_value(slot_cells, constant_values);
        (!script_value.is_block() && !script_value.is_unset())
            .then(|| SplitValue::copy_value(script_value))
    }

    /// The array it is, when it is one.
    #[inline(always)]
    pub(super) fn view_array<'value>(
        self,
        slot_cells: &'value [ScriptValue],
        constant_values: &'value [ScriptValue],
    ) -> Option<ArrayView<'value>> {
        if self.0 & NUMBER_MARK != 0 {
            return None;
        }
        let script_value = if self.0 & CONSTANT_MARK != 0 {
            constant_values.get(usize::from(self.0 ^ CONSTANT_MARK))?
        } else {
            slot_cells.get(usize::from(self.0))?
        };
        match script_value {
            ScriptValue::ArrayItems(array_value) => Some(array_value.find_view()),
            _ => None,
        }
    }

    /// A number, and a string for a function that reads one; `None` for
    /// any other value.
    #[inline(always)]
    pub(super) fn view_operand<'value, const READS_TEXT: bool>(
        self,
        slot_cells: &'value [ScriptValue],
        constant_values: &'value [ScriptValue],
    ) -> Option<ValueView<'value>> {
        if self.0 & NUMBER_MARK != 0 {
            return Some(ValueView::IntegerNumber(self.read_number()));
        }
        let script_value = if self.0 & CONSTANT_MARK != 0 {
            constant_values.get(usize::from(self.0 ^ CONSTANT_MARK))?
        } else {
            slot_cells.get(usize::from(self.0))?
        };
        // The two usual kinds by a comparison each, not by a jump through a
        // table.
        match script_value {
            ScriptValue::FloatNumber(float_value) => Some(ValueView::FloatNumber(*float_value)),
            ScriptValue::IntegerNumber(whole_number) => {
                Some(ValueView::IntegerNumber(*whole_number))
            }
            _ => match script_value {
                ScriptValue::TextString(text_value) if READS_TEXT => {
                    Some(ValueView::TextBytes(text_value.find_bytes()))
                }
                _ => None,
            },
        }
    }
}

/// Where a call's values are, and where what it gives goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct NumberPlace {
    pub(super) target_slot: StepSlot,
    pub(super) operand_items: [PackedOperand; MOST_OPERANDS],
}

type CallRoutine = fn(&mut [ScriptValue], &[ScriptValue], &NumberPlace) -> bool;

/// A function's routine: gives `false`, with nothing done, for values the
/// quick rules don't know.
#[derive(Debug, Clone, Copy)]
pub(super) struct NumberRoutine(CallRoutine);

impl PartialEq for NumberRoutine {
    fn eq(&self, other_call: &NumberRoutine) -> bool {
        core::ptr::fn_addr_eq(self.0, other_call.0)
    }
}

impl NumberRoutine {
    /// The routine of a function for that many values; `None` when it has
    /// none.
    pub(super) fn find_call(function_number: i64, argument_count: u32) -> Option<NumberRoutine> {
        macro_rules! pick_routine {
            ($($function_name:ident: $count:literal,)*) => {
                match (function_number, argument_count) {
                    $(($function_name, $count) => {
                        call_directly::<{ $function_name }, $count, { reads_text($function_name) }>
                            as CallRoutine
                    })*
                    _ => return None,
                }
            };
        }
        Some(NumberRoutine(pick_routine! {
            ABSOLUTE_FUNCTION: 1,
            ROUND_UP_FUNCTION: 1,
            ROUND_DOWN_FUNCTION: 1,
            ROUND_FUNCTION: 1,
            SQUARE_ROOT_FUNCTION: 1,
            EXPONENTIAL_FUNCTION: 1,
            NATURAL_LOG_FUNCTION: 1,
            COMMON_LOG_FUNCTION: 1,
            TO_RADIANS_FUNCTION: 1,
            TO_DEGREES_FUNCTION: 1,
            IS_FINITE_FUNCTION: 1,
            IS_INFINITE_FUNCTION: 1,
            IS_NAN_FUNCTION: 1,
            READ_BINARY_FUNCTION: 1,
            WRITE_BINARY_FUNCTION: 1,
            READ_HEX_FUNCTION: 1,
            WRITE_HEX_FUNCTION: 1,
            READ_OCTAL_FUNCTION: 1,
            WRITE_OCTAL_FUNCTION: 1,
            ROUND_FUNCTION: 2,
            INTEGER_VALUE_FUNCTION: 2,
            RAISE_FUNCTION: 2,
            RAISE_FLOAT_FUNCTION: 2,
            DIVIDE_WHOLE_FUNCTION: 2,
            REMAINDER_FUNCTION: 2,
            DIVIDE_FLOAT_FUNCTION: 2,
            HYPOTENUSE_FUNCTION: 2,
            LEAST_PAIR_FUNCTION: 2,
            GREATEST_PAIR_FUNCTION: 2,
            LEAST_FUNCTION: 3,
            GREATEST_FUNCTION: 3,
            CONVERT_BASE_FUNCTION: 3,
        }))
    }

    /// The routine of a function on arrays (`quick_arrays.rs`) for that
    /// many values; `None` for one that has none, as `array_rand`, which
    /// needs the script's random numbers.
    #[cfg(not(nphp_runtime))]
    pub(super) fn find_array_call(
        function_number: i64,
        argument_count: u32,
        (target_slot, operand_items): (StepSlot, &[PackedOperand; MOST_OPERANDS]),
    ) -> Option<NumberRoutine> {
        let given_operands = &operand_items[..(argument_count as usize).min(MOST_OPERANDS)];
        if is_part_function(function_number) {
            let reads_target = given_operands.iter().any(|packed_operand| {
                u32::from(packed_operand.0 & !MOVED_MARK) == u32::from(target_slot)
            });
            return NumberRoutine::find_text_call(function_number, argument_count, reads_target);
        }
        if gives_new_array(function_number)
            && !given_operands.iter().any(|packed_operand| {
                u32::from(packed_operand.0 & !MOVED_MARK) == u32::from(target_slot)
            })
        {
            return NumberRoutine::find_renewing_call(function_number, argument_count);
        }
        // The tests of a key, with their values where they mostly are.
        let is_usual = given_operands
            .iter()
            .enumerate()
            .all(|(argument_index, packed_operand)| {
                let usual_mark = if takes_constant(function_number, argument_index) {
                    CONSTANT_MARK
                } else {
                    0
                };
                packed_operand.0 & (MOVED_MARK | CONSTANT_MARK) == usual_mark
            });
        if is_usual {
            let test_routine = match (function_number, argument_count) {
                (HAS_KEY_FUNCTION, 2) => test_key_directly::<HAS_KEY_FUNCTION, 2> as CallRoutine,
                (KEY_EXISTS_FUNCTION, 2) => test_key_directly::<KEY_EXISTS_FUNCTION, 2>,
                (NAMED_KEY_FUNCTION, 2) => test_key_directly::<NAMED_KEY_FUNCTION, 2>,
                (JOINED_KEY_LOOK, 3) => test_key_directly::<JOINED_KEY_LOOK, 3>,
                (FIRST_KEY_FUNCTION, 1) => read_end_directly::<FIRST_KEY_FUNCTION>,
                (LAST_KEY_FUNCTION, 1) => read_end_directly::<LAST_KEY_FUNCTION>,
                (FIRST_VALUE_FUNCTION, 1) => read_end_directly::<FIRST_VALUE_FUNCTION>,
                (LAST_VALUE_FUNCTION, 1) => read_end_directly::<LAST_VALUE_FUNCTION>,
                (IS_LIST_FUNCTION, 1) => read_end_directly::<IS_LIST_FUNCTION>,
                _ => return NumberRoutine::find_any_call(function_number, argument_count),
            };
            return Some(NumberRoutine(test_routine));
        }
        NumberRoutine::find_any_call(function_number, argument_count)
    }

    /// [`Self::find_array_call`] of a function that gives a new array, whose
    /// target is none of its values.
    #[cfg(not(nphp_runtime))]
    fn find_renewing_call(function_number: i64, argument_count: u32) -> Option<NumberRoutine> {
        macro_rules! pick_routine {
            ($($function_name:ident: $count:literal,)*) => {
                match (function_number, argument_count) {
                    $(($function_name, $count) => {
                        renew_array_directly::<{ $function_name }, $count> as CallRoutine
                    })*
                    _ => return None,
                }
            };
        }
        Some(NumberRoutine(pick_routine! {
            LIST_KEYS_FUNCTION: 1,
            LIST_KEYS_FUNCTION: 2,
            LIST_KEYS_FUNCTION: 3,
            LIST_VALUES_FUNCTION: 1,
            COUNT_VALUES_FUNCTION: 1,
            COLUMN_FUNCTION: 2,
            COLUMN_FUNCTION: 3,
            RANGE_FUNCTION: 2,
            RANGE_FUNCTION: 3,
            MERGE_FUNCTION: 2,
            MERGE_FUNCTION: 3,
            REPLACE_ITEMS_FUNCTION: 2,
            MERGE_DEEP_FUNCTION: 2,
            REPLACE_DEEP_FUNCTION: 2,
            REPLACE_ITEMS_FUNCTION: 3,
            COMBINE_FUNCTION: 2,
            FILL_LIST_FUNCTION: 3,
            FILL_KEYS_FUNCTION: 2,
            PAD_ARRAY_FUNCTION: 3,
            FLIP_ARRAY_FUNCTION: 1,
            SLICE_ARRAY_FUNCTION: 2,
            SLICE_ARRAY_FUNCTION: 3,
            CHUNK_ARRAY_FUNCTION: 2,
            REVERSE_ARRAY_FUNCTION: 1,
            REVERSE_ARRAY_FUNCTION: 2,
            UNIQUE_VALUES_FUNCTION: 1,
            CHANGE_CASE_FUNCTION: 1,
            CHANGE_CASE_FUNCTION: 2,
        }))
    }

    /// The routine of a function of `text_parts.rs` for that many values;
    /// `None` when it has none.
    #[cfg(not(nphp_runtime))]
    fn find_text_call(
        function_number: i64,
        argument_count: u32,
        reads_target: bool,
    ) -> Option<NumberRoutine> {
        macro_rules! pick_routine {
            ($($function_name:ident: $count:literal,)*) => {
                match (function_number, argument_count) {
                    $(($function_name, $count) => {
                        if const { gives_new_text($function_name) } && !reads_target {
                            renew_text_directly::<{ $function_name }, $count> as CallRoutine
                        } else {
                            call_text_directly::<{ $function_name }, $count> as CallRoutine
                        }
                    })*
                    _ => return None,
                }
            };
        }
        Some(NumberRoutine(pick_routine! {
            TEXT_LENGTH_FUNCTION: 1,
            NAMED_TEXT_LENGTH_FUNCTION: 1,
            CUT_TEXT_FUNCTION: 2,
            CUT_TEXT_FUNCTION: 3,
            NAMED_CUT_TEXT_FUNCTION: 2,
            NAMED_CUT_TEXT_FUNCTION: 3,
            FIND_TEXT_FUNCTION: 2,
            FIND_TEXT_FUNCTION: 3,
            NAMED_FIND_TEXT_FUNCTION: 2,
            NAMED_FIND_TEXT_FUNCTION: 3,
            HOLDS_TEXT_FUNCTION: 2,
            NAMED_HOLDS_TEXT_FUNCTION: 2,
            STARTS_TEXT_FUNCTION: 2,
            NAMED_STARTS_TEXT_FUNCTION: 2,
            CUT_FOUND_FUNCTION: 2,
            CUT_FOUND_FUNCTION: 3,
            NAMED_CUT_FOUND_FUNCTION: 2,
            NAMED_CUT_FOUND_FUNCTION: 3,
            ENDS_TEXT_FUNCTION: 2,
            FIND_ANY_CASE_FUNCTION: 2,
            FIND_ANY_CASE_FUNCTION: 3,
            FIND_LAST_FUNCTION: 2,
            FIND_LAST_FUNCTION: 3,
            FIND_LAST_ANY_CASE_FUNCTION: 2,
            FIND_LAST_ANY_CASE_FUNCTION: 3,
            CUT_FOUND_ALIAS_FUNCTION: 2,
            CUT_FOUND_ALIAS_FUNCTION: 3,
            CUT_ANY_CASE_FUNCTION: 2,
            CUT_ANY_CASE_FUNCTION: 3,
            CUT_LAST_FUNCTION: 2,
            CUT_LAST_FUNCTION: 3,
            COMPARE_TEXTS_FUNCTION: 2,
            COMPARE_STARTS_FUNCTION: 3,
            COMPARE_ANY_CASE_FUNCTION: 2,
            COMPARE_STARTS_ANY_CASE_FUNCTION: 3,
            COLLATE_FUNCTION: 2,
            COMPARE_NATURALLY_FUNCTION: 2,
            COMPARE_NATURALLY_ANY_CASE_FUNCTION: 2,
            COMPARE_PART_FUNCTION: 3,
            COUNT_FOUND_FUNCTION: 2,
            COUNT_FOUND_FUNCTION: 3,
            REPLACE_PART_FUNCTION: 3,
            COUNT_START_IN_FUNCTION: 2,
            COUNT_START_IN_FUNCTION: 3,
            COUNT_START_OUT_FUNCTION: 2,
            COUNT_START_OUT_FUNCTION: 3,
            CUT_AT_ANY_FUNCTION: 2,
            READ_TOKEN_FUNCTION: 1,
            READ_TOKEN_FUNCTION: 2,
            COUNT_WORDS_FUNCTION: 1,
            COUNT_WORDS_FUNCTION: 2,
            COUNT_WORDS_FUNCTION: 3,
            COUNT_BYTES_FUNCTION: 1,
            COUNT_BYTES_FUNCTION: 2,
            READ_BYTE_FUNCTION: 1,
            CREATE_BYTE_FUNCTION: 1,
            COMPARE_VERSIONS_FUNCTION: 2,
            COMPARE_VERSIONS_FUNCTION: 3,
            TRIM_BOTH_FUNCTION: 1,
            TRIM_BOTH_FUNCTION: 2,
            NAMED_TRIM_BOTH_FUNCTION: 1,
            NAMED_TRIM_BOTH_FUNCTION: 2,
            JOIN_ITEMS_FUNCTION: 1,
            JOIN_ITEMS_FUNCTION: 2,
            NAMED_JOIN_ITEMS_FUNCTION: 1,
            NAMED_JOIN_ITEMS_FUNCTION: 2,
            TRANSLATE_TEXT_FUNCTION: 2,
            TRANSLATE_TEXT_FUNCTION: 3,
            NAMED_TRANSLATE_TEXT_FUNCTION: 2,
            NAMED_TRANSLATE_TEXT_FUNCTION: 3,
            REPLACE_TEXTS_FUNCTION: 3,
            NAMED_REPLACE_TEXTS_FUNCTION: 3,
            TRIM_START_FUNCTION: 1,
            TRIM_START_FUNCTION: 2,
            TRIM_END_FUNCTION: 1,
            TRIM_END_FUNCTION: 2,
            TRIM_END_ALIAS_FUNCTION: 1,
            TRIM_END_ALIAS_FUNCTION: 2,
            REPLACE_ANY_CASE_FUNCTION: 3,
            PAD_TEXT_FUNCTION: 2,
            PAD_TEXT_FUNCTION: 3,
            REPEAT_TEXT_FUNCTION: 2,
            REVERSE_TEXT_FUNCTION: 1,
            LOWER_TEXT_FUNCTION: 1,
            UPPER_TEXT_FUNCTION: 1,
            UPPER_FIRST_FUNCTION: 1,
            LOWER_FIRST_FUNCTION: 1,
            UPPER_WORDS_FUNCTION: 1,
            UPPER_WORDS_FUNCTION: 2,
            WRAP_WORDS_FUNCTION: 2,
            WRAP_WORDS_FUNCTION: 3,
            BREAK_LINES_FUNCTION: 1,
            BREAK_LINES_FUNCTION: 2,
            SPLIT_CHUNKS_FUNCTION: 2,
            SPLIT_CHUNKS_FUNCTION: 3,
            JOIN_ITEMS_ALIAS_FUNCTION: 1,
            JOIN_ITEMS_ALIAS_FUNCTION: 2,
            SPLIT_TEXT_FUNCTION: 2,
            SPLIT_TEXT_FUNCTION: 3,
            LIST_PIECES_FUNCTION: 1,
            LIST_PIECES_FUNCTION: 2,
            SHUFFLE_TEXT_FUNCTION: 1,
            INCREMENT_TEXT_FUNCTION: 1,
            DECREMENT_TEXT_FUNCTION: 1,
            COUNT_ALIKE_FUNCTION: 2,
            MEASURE_DISTANCE_FUNCTION: 2,
            SOUND_CODE_FUNCTION: 1,
            PHONE_CODE_FUNCTION: 1,
            PHONE_CODE_FUNCTION: 2,
            ROTATE_LETTERS_FUNCTION: 1,
            REORDER_HEBREW_FUNCTION: 1,
            STRIP_TAGS_FUNCTION: 1,
            STRIP_TAGS_FUNCTION: 2,
            READ_FIELDS_FUNCTION: 1,
            MEASURE_ALIKE_FUNCTION: 3,
        }))
    }

    /// [`Self::find_array_call`] with the values anywhere.
    #[cfg(not(nphp_runtime))]
    fn find_any_call(function_number: i64, argument_count: u32) -> Option<NumberRoutine> {
        macro_rules! pick_routine {
            ($($function_name:ident: $count:literal,)*) => {
                match (function_number, argument_count) {
                    $(($function_name, $count) => {
                        if const { is_number_look($function_name) } {
                            look_directly::<{ $function_name }, $count> as CallRoutine
                        } else {
                            call_array_directly::<{ $function_name }, $count> as CallRoutine
                        }
                    })*
                    _ => return None,
                }
            };
        }
        Some(NumberRoutine(pick_routine! {
            IN_ARRAY_FUNCTION: 2,
            IN_ARRAY_FUNCTION: 3,
            NAMED_SEARCH_FUNCTION: 2,
            NAMED_SEARCH_FUNCTION: 3,
            SEARCH_FUNCTION: 2,
            SEARCH_FUNCTION: 3,
            HAS_KEY_FUNCTION: 2,
            KEY_EXISTS_FUNCTION: 2,
            NAMED_KEY_FUNCTION: 2,
            LIST_KEYS_FUNCTION: 1,
            LIST_KEYS_FUNCTION: 2,
            LIST_KEYS_FUNCTION: 3,
            LIST_VALUES_FUNCTION: 1,
            FIRST_KEY_FUNCTION: 1,
            LAST_KEY_FUNCTION: 1,
            FIRST_VALUE_FUNCTION: 1,
            LAST_VALUE_FUNCTION: 1,
            IS_LIST_FUNCTION: 1,
            COUNT_VALUES_FUNCTION: 1,
            SUM_FUNCTION: 1,
            PRODUCT_FUNCTION: 1,
            COLUMN_FUNCTION: 2,
            COLUMN_FUNCTION: 3,
            RANGE_FUNCTION: 2,
            RANGE_FUNCTION: 3,
            PLAN_KEYS_LOOK: 1,
            PLAN_VALUES_LOOK: 1,
            PLAN_COUNTS_LOOK: 1,
            PLAN_MATCHES_LOOK: 2,
            PLAN_MATCHES_LOOK: 3,
            PLAN_COLUMN_LOOK: 2,
            PLAN_ROWS_LOOK: 3,
            PLAN_RANGE_LOOK: 2,
            PLAN_RANGE_LOOK: 3,
            PLAN_FLOATS_LOOK: 3,
            READ_KEYS_LOOK: 3,
            READ_VALUES_LOOK: 3,
            READ_COUNTS_LOOK: 3,
            READ_COLUMN_LOOK: 3,
            READ_ROWS_LOOK: 3,
            READ_RANGE_LOOK: 2,
            READ_FLOATS_LOOK: 3,
            COUNT_RESULT_LOOK: 1,
            COUNT_RANGE_LOOK: 1,
            SUM_COUNTS_LOOK: 1,
            KEEP_ARRAY_LOOK: 1,
            JOINED_KEY_LOOK: 3,
        }))
    }

    #[inline(always)]
    pub(super) fn run_call(
        self,
        slot_cells: &mut [ScriptValue],
        constant_values: &[ScriptValue],
        call_place: &NumberPlace,
    ) -> bool {
        (self.0)(slot_cells, constant_values, call_place)
    }
}

/// Whether [`test_key_directly`] takes a value from the script's own ones:
/// the text of [`JOINED_KEY_LOOK`].
#[cfg(not(nphp_runtime))]
const fn takes_constant(function_number: i64, argument_index: usize) -> bool {
    function_number == JOINED_KEY_LOOK && argument_index == 0
}

/// Whether a value has nothing to let go of.
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn is_plain_value(script_value: &ScriptValue) -> bool {
    matches!(
        script_value,
        ScriptValue::NoValue
            | ScriptValue::NullValue
            | ScriptValue::BooleanValue(_)
            | ScriptValue::IntegerNumber(_)
            | ScriptValue::FloatNumber(_)
    )
}

/// The routine of a test whether an array has a key, with each value in a
/// slot but for one [`takes_constant`] names: anything else in
/// [`call_array_directly`].
#[cfg(not(nphp_runtime))]
fn test_key_directly<const FUNCTION_NUMBER: i64, const ARGUMENT_COUNT: u32>(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &NumberPlace,
) -> bool {
    let read_value = |argument_index: usize| {
        let packed_operand = call_place.operand_items[argument_index];
        if takes_constant(FUNCTION_NUMBER, argument_index) {
            constant_values.get(usize::from(packed_operand.0 ^ CONSTANT_MARK))
        } else {
            slot_cells.get(usize::from(packed_operand.0))
        }
    };
    let find_key = || {
        if FUNCTION_NUMBER == JOINED_KEY_LOOK {
            has_joined_key(read_value(0)?, read_value(1)?, read_value(2)?)
        } else {
            read_value(0)?.is_key_of(read_value(1)?.view_array()?)
        }
    };
    if let Some(has_key) = find_key()
        && let Some(target_cell) = slot_cells.get_mut(usize::from(call_place.target_slot))
        && is_plain_value(target_cell)
    {
        target_cell.write_unheld(ScriptValue::BooleanValue(has_key));
        return true;
    }
    call_array_directly::<FUNCTION_NUMBER, ARGUMENT_COUNT>(slot_cells, constant_values, call_place)
}

/// The routine of a function that reads an end of an array in a slot: a
/// whole number or a boolean here, with nothing to keep for a call, anything
/// else in [`call_array_directly`].
#[cfg(not(nphp_runtime))]
fn read_end_directly<const FUNCTION_NUMBER: i64>(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &NumberPlace,
) -> bool {
    // A boolean as its number: a value built in memory would be written in
    // parts and read whole, for which a processor waits.
    let find_end = || {
        let array_view = slot_cells
            .get(usize::from(call_place.operand_items[0].0))?
            .view_array()?;
        let place_items = array_view.read_place_items();
        let place_index = if matches!(FUNCTION_NUMBER, LAST_KEY_FUNCTION | LAST_VALUE_FUNCTION) {
            place_items.len().wrapping_sub(1)
        } else {
            0
        };
        let end_item = place_items
            .get(place_index)
            .filter(|end_item| !end_item.is_unset())?;
        if matches!(FUNCTION_NUMBER, FIRST_VALUE_FUNCTION | LAST_VALUE_FUNCTION) {
            // A reference is no whole number.
            return end_item.read_whole();
        }
        let has_list_form = array_view.is_list();
        if FUNCTION_NUMBER == IS_LIST_FUNCTION {
            return if has_list_form {
                // With no place emptied its keys are those of its places.
                (array_view.count_elements() == place_items.len()).then_some(1)
            } else {
                // Some key is 0 in a list, so the first one is.
                (array_view.find_place_key(0) != ArrayKey::WholeNumber(0)).then_some(0)
            };
        }
        if has_list_form {
            return Some(place_index as i64);
        }
        match array_view.find_place_key(place_index) {
            ArrayKey::WholeNumber(key_number) => Some(key_number),
            ArrayKey::TextKey(_) => None,
        }
    };
    if let Some(end_number) = find_end()
        && let Some(target_cell) = slot_cells.get_mut(usize::from(call_place.target_slot))
        && is_plain_value(target_cell)
    {
        if FUNCTION_NUMBER == IS_LIST_FUNCTION {
            target_cell.write_unheld(ScriptValue::BooleanValue(end_number != 0));
        } else {
            target_cell.write_unheld(ScriptValue::IntegerNumber(end_number));
        }
        return true;
    }
    call_array_directly::<FUNCTION_NUMBER, 1>(slot_cells, constant_values, call_place)
}

/// The routine of a look at a range: numbers here, with nothing to keep for
/// a call and nothing to let go of, anything else in
/// [`call_array_directly`].
#[cfg(not(nphp_runtime))]
fn look_directly<const FUNCTION_NUMBER: i64, const ARGUMENT_COUNT: u32>(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &NumberPlace,
) -> bool {
    let has_moved = call_place.operand_items[..ARGUMENT_COUNT as usize]
        .iter()
        .any(|packed_operand| packed_operand.0 & MOVED_MARK != 0);
    if !has_moved
        && let Some(given_number) = look_at_numbers(
            FUNCTION_NUMBER,
            ARGUMENT_COUNT,
            #[inline(always)]
            |argument_index| {
                call_place.operand_items[argument_index as usize]
                    .find_value(slot_cells, constant_values)
            },
        )
        && let Some(target_cell) = slot_cells.get_mut(usize::from(call_place.target_slot))
        && is_plain_value(target_cell)
    {
        target_cell.write_unheld(create_number_value(given_number));
        return true;
    }
    call_array_directly::<FUNCTION_NUMBER, ARGUMENT_COUNT>(slot_cells, constant_values, call_place)
}

/// What one function on arrays gives for that many values, each where it is.
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn give_array_value<const FUNCTION_NUMBER: i64, const ARGUMENT_COUNT: u32>(
    slot_cells: &[ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &NumberPlace,
) -> Option<ScriptValue> {
    call_quick_array(
        FUNCTION_NUMBER,
        ARGUMENT_COUNT,
        #[inline(always)]
        |argument_index| {
            call_place.operand_items[argument_index as usize]
                .find_value(slot_cells, constant_values)
        },
        // Never called: no function here takes a random number.
        |last_number| last_number,
    )
}

/// The routine of one function on arrays with that many values.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn call_array_directly<const FUNCTION_NUMBER: i64, const ARGUMENT_COUNT: u32>(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &NumberPlace,
) -> bool {
    let Some(given_value) = give_array_value::<FUNCTION_NUMBER, ARGUMENT_COUNT>(
        slot_cells,
        constant_values,
        call_place,
    ) else {
        return false;
    };
    release_moved_operands::<ARGUMENT_COUNT>(slot_cells, call_place);
    let Some(target_cell) = slot_cells.get_mut(usize::from(call_place.target_slot)) else {
        return false;
    };
    replace_value(target_cell, given_value);
    true
}

/// The routine of one function that gives a new array, where the target is
/// none of its values: the array takes the block of the one there, when it
/// can.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn renew_array_directly<const FUNCTION_NUMBER: i64, const ARGUMENT_COUNT: u32>(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &NumberPlace,
) -> bool {
    let target_index = usize::from(call_place.target_slot);
    let Some(target_cell) = slot_cells.get_mut(target_index) else {
        return false;
    };
    let mut spare_item = core::mem::replace(target_cell, ScriptValue::NoValue);
    let given_value = lend_spare(&mut spare_item, || {
        give_array_value::<FUNCTION_NUMBER, ARGUMENT_COUNT>(slot_cells, constant_values, call_place)
    });
    let Some(target_cell) = slot_cells.get_mut(target_index) else {
        return false;
    };
    // Nothing is there now.
    let Some(given_value) = given_value else {
        target_cell.write_unheld(spare_item);
        return false;
    };
    target_cell.write_unheld(given_value);
    release_moved_operands::<ARGUMENT_COUNT>(slot_cells, call_place);
    true
}

/// What one function on strings gives for that many values; `make_text`
/// makes its string.
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn give_text_value<const FUNCTION_NUMBER: i64, const ARGUMENT_COUNT: u32>(
    slot_cells: &[ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &NumberPlace,
    make_text: impl TextPlace,
) -> Option<ScriptValue> {
    run_part_quickly(
        (FUNCTION_NUMBER, ARGUMENT_COUNT),
        #[inline(always)]
        |argument_index| {
            match call_place.operand_items[argument_index as usize % MOST_OPERANDS]
                .find_value(slot_cells, constant_values)
            {
                ScriptValue::TextString(text_value) => {
                    ValueView::TextBytes(text_value.find_bytes())
                }
                ScriptValue::IntegerNumber(whole_number) => ValueView::IntegerNumber(*whole_number),
                ScriptValue::NullValue => ValueView::NullValue,
                ScriptValue::BooleanValue(boolean_value) => ValueView::BooleanValue(*boolean_value),
                ScriptValue::ArrayItems(array_value) => {
                    ValueView::ArrayItems(array_value.find_view())
                }
                // The interpreter's loop makes a call with any other.
                _ => ValueView::FloatNumber(0.0),
            }
        },
        make_text,
    )
}

/// The routine of one function on strings with that many values.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn call_text_directly<const FUNCTION_NUMBER: i64, const ARGUMENT_COUNT: u32>(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &NumberPlace,
) -> bool {
    let Some(given_value) = give_text_value::<FUNCTION_NUMBER, ARGUMENT_COUNT>(
        slot_cells,
        constant_values,
        call_place,
        |made_bytes: &[u8]| TextValue::copy_bytes(made_bytes).map(ScriptValue::TextString),
    ) else {
        return false;
    };
    release_moved_operands::<ARGUMENT_COUNT>(slot_cells, call_place);
    let Some(target_cell) = slot_cells.get_mut(usize::from(call_place.target_slot)) else {
        return false;
    };
    replace_value(target_cell, given_value);
    true
}

/// The routine of one that gives a new string, where the target is none of
/// its values: a string only the target has is made the new one.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn renew_text_directly<const FUNCTION_NUMBER: i64, const ARGUMENT_COUNT: u32>(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &NumberPlace,
) -> bool {
    let target_index = usize::from(call_place.target_slot);
    let Some(target_cell) = slot_cells.get_mut(target_index) else {
        return false;
    };
    let mut spare_value = core::mem::replace(target_cell, ScriptValue::NoValue);
    let given_value = give_text_value::<FUNCTION_NUMBER, ARGUMENT_COUNT>(
        slot_cells,
        constant_values,
        call_place,
        |made_bytes: &[u8]| {
            if let ScriptValue::TextString(spare_text) = &mut spare_value
                && spare_text.replace_short(&[made_bytes], made_bytes.len())
            {
                return Some(spare_value.take_value());
            }
            TextValue::copy_bytes(made_bytes).map(ScriptValue::TextString)
        },
    );
    let Some(target_cell) = slot_cells.get_mut(target_index) else {
        return false;
    };
    // Nothing is there now.
    let Some(given_value) = given_value else {
        target_cell.write_unheld(spare_value);
        return false;
    };
    target_cell.write_unheld(given_value);
    release_moved_operands::<ARGUMENT_COUNT>(slot_cells, call_place);
    true
}

/// Lets go of a call's values that nothing uses after it.
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn release_moved_operands<const ARGUMENT_COUNT: u32>(
    slot_cells: &mut [ScriptValue],
    call_place: &NumberPlace,
) {
    for packed_operand in &call_place.operand_items[..ARGUMENT_COUNT as usize] {
        if packed_operand.0 & MOVED_MARK != 0
            && let Some(moved_cell) = slot_cells.get_mut(usize::from(packed_operand.0 ^ MOVED_MARK))
        {
            release_given_value(moved_cell);
        }
    }
}

/// Whether a function's quick rules know strings.
const fn reads_text(function_number: i64) -> bool {
    matches!(
        function_number,
        READ_BINARY_FUNCTION
            | READ_HEX_FUNCTION
            | READ_OCTAL_FUNCTION
            | CONVERT_BASE_FUNCTION
            | INTEGER_VALUE_FUNCTION
    )
}

/// The routine of one function with that many values: a float function's
/// usual numbers here, with nothing to keep for a call, the others in
/// [`call_with_rules`].
fn call_directly<const FUNCTION_NUMBER: i64, const ARGUMENT_COUNT: u32, const READS_TEXT: bool>(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &NumberPlace,
) -> bool {
    if const { finds_extreme(FUNCTION_NUMBER) } {
        return call_extreme::<FUNCTION_NUMBER, ARGUMENT_COUNT>(
            slot_cells,
            constant_values,
            call_place,
        );
    }
    if const { !has_usual_form(FUNCTION_NUMBER, ARGUMENT_COUNT) } {
        return call_with_rules::<FUNCTION_NUMBER, ARGUMENT_COUNT, READS_TEXT>(
            slot_cells,
            constant_values,
            call_place,
        );
    }
    if let Some(given_float) = compute_usual_call::<FUNCTION_NUMBER, ARGUMENT_COUNT>(
        slot_cells,
        constant_values,
        call_place,
    ) && let Some(target_cell) = find_plain_cell(slot_cells, call_place.target_slot)
    {
        write_plain_cell(target_cell, ScriptValue::FloatNumber(given_float));
        return true;
    }
    // Any other values are for the step's long way: a call of it from here
    // would have the registers the quick one works in kept and put back
    // each time. But two whole numbers are usual for `**`.
    FUNCTION_NUMBER == RAISE_FUNCTION
        && call_out_of_line::<FUNCTION_NUMBER, ARGUMENT_COUNT, READS_TEXT>(
            slot_cells,
            constant_values,
            call_place,
        )
}

/// A slot whose value there is nothing to let go of; `None` for a string
/// and an array.
#[inline(always)]
fn find_plain_cell(
    slot_cells: &mut [ScriptValue],
    step_slot: StepSlot,
) -> Option<&mut ScriptValue> {
    slot_cells
        .get_mut(usize::from(step_slot))
        .filter(|slot_cell| {
            !matches!(
                slot_cell,
                ScriptValue::TextString(_) | ScriptValue::ArrayItems(_)
            )
        })
}

/// Writes a [`find_plain_cell`].
#[inline(always)]
fn write_plain_cell(plain_cell: &mut ScriptValue, new_value: ScriptValue) {
    plain_cell.write_unheld(new_value);
}

/// Whether a function is `min` or `max`.
const fn finds_extreme(function_number: i64) -> bool {
    matches!(
        function_number,
        LEAST_PAIR_FUNCTION | GREATEST_PAIR_FUNCTION | LEAST_FUNCTION | GREATEST_FUNCTION
    )
}

/// The size up to which every whole number is a float too.
const LARGEST_EXACT_WHOLE: u64 = 1 << 53;

/// `min` and `max` of numbers: whole ones compared as they are, others as
/// floats, with no jump for which one it is, as that can't be guessed.
/// `false`, with nothing done, for whole numbers among floats that are no
/// float themselves ([`LARGEST_EXACT_WHOLE`]) and for a value that is no
/// number.
#[inline(always)]
fn call_extreme<const FUNCTION_NUMBER: i64, const ARGUMENT_COUNT: u32>(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &NumberPlace,
) -> bool {
    let takes_greatest = matches!(FUNCTION_NUMBER, GREATEST_PAIR_FUNCTION | GREATEST_FUNCTION);
    let is_pair = matches!(
        FUNCTION_NUMBER,
        LEAST_PAIR_FUNCTION | GREATEST_PAIR_FUNCTION
    );
    let mut number_items = [(true, 0); MOST_OPERANDS];
    let given_items = &mut number_items[..ARGUMENT_COUNT as usize];
    let mut are_whole = true;
    for (number_item, number_operand) in given_items.iter_mut().zip(call_place.operand_items) {
        let Some((is_whole, number_bits)) = number_operand.view_bits(slot_cells, constant_values)
        else {
            return false;
        };
        are_whole &= is_whole;
        *number_item = (is_whole, number_bits);
    }
    let (is_found_whole, found_bits) = if are_whole {
        let whole_items = given_items
            .iter()
            .map(|&(_, number_bits)| number_bits.cast_signed());
        let found_whole = if takes_greatest {
            whole_items.max()
        } else {
            whole_items.min()
        };
        (true, found_whole.unwrap_or_default().cast_unsigned())
    } else {
        let mut found_number = None;
        for &(is_whole, number_bits) in given_items.iter() {
            // One jump for the two tests: the kind alone can't be guessed.
            if is_whole & (number_bits.cast_signed().unsigned_abs() > LARGEST_EXACT_WHOLE) {
                return false;
            }
            let next_float = choose_bits(
                is_whole,
                convert_whole(number_bits.cast_signed()).to_bits(),
                number_bits,
            );
            found_number = Some(match found_number {
                None => (next_float, is_whole, number_bits),
                Some((found_float, is_found_whole, found_bits)) => {
                    let (left_float, right_float) =
                        (f64::from_bits(found_float), f64::from_bits(next_float));
                    // Of two, PHP gives the second one unless the first is
                    // at least it, or below it: so of NAN and a number, and
                    // of `min(1, 1.0)`. Of more, the first stays then.
                    let is_ordered = match (is_pair, takes_greatest) {
                        (true, true) => left_float >= right_float,
                        (true, false) | (false, true) => left_float < right_float,
                        (false, false) => right_float < left_float,
                    };
                    let takes_next = is_ordered != is_pair;
                    (
                        choose_bits(takes_next, next_float, found_float),
                        (is_whole & takes_next) | (is_found_whole & !takes_next),
                        choose_bits(takes_next, number_bits, found_bits),
                    )
                }
            });
        }
        let Some((_, is_found_whole, found_bits)) = found_number else {
            return false;
        };
        (is_found_whole, found_bits)
    };
    let Some(target_cell) = find_plain_cell(slot_cells, call_place.target_slot) else {
        return false;
    };
    // The same steps for both kinds: which it is can't be guessed.
    write_plain_cell(
        target_cell,
        if is_found_whole {
            ScriptValue::IntegerNumber(found_bits.cast_signed())
        } else {
            ScriptValue::FloatNumber(f64::from_bits(found_bits))
        },
    );
    true
}

/// What a function of [`has_usual_form`] gives for its usual numbers.
#[inline(always)]
fn compute_usual_call<const FUNCTION_NUMBER: i64, const ARGUMENT_COUNT: u32>(
    slot_cells: &[ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &NumberPlace,
) -> Option<f64> {
    let [first_operand, second_operand, _] = call_place.operand_items;
    let (first_float, is_first_whole) = first_operand.view_float(slot_cells, constant_values)?;
    if ARGUMENT_COUNT == 1 {
        return find_usual_float(FUNCTION_NUMBER, first_float, None);
    }
    let (second_float, is_second_whole) = second_operand.view_float(slot_cells, constant_values)?;
    // `**` of two whole numbers may be one.
    if FUNCTION_NUMBER == RAISE_FUNCTION && is_first_whole && is_second_whole {
        return None;
    }
    find_usual_float(FUNCTION_NUMBER, first_float, Some(second_float))
}

/// [`call_with_rules`] out of [`call_directly`]'s way.
#[cold]
#[inline(never)]
fn call_out_of_line<
    const FUNCTION_NUMBER: i64,
    const ARGUMENT_COUNT: u32,
    const READS_TEXT: bool,
>(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &NumberPlace,
) -> bool {
    call_with_rules::<FUNCTION_NUMBER, ARGUMENT_COUNT, READS_TEXT>(
        slot_cells,
        constant_values,
        call_place,
    )
}

/// A call by all the quick rules.
#[inline(always)]
fn call_with_rules<
    const FUNCTION_NUMBER: i64,
    const ARGUMENT_COUNT: u32,
    const READS_TEXT: bool,
>(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &NumberPlace,
) -> bool {
    let NumberPlace {
        target_slot,
        operand_items,
    } = *call_place;
    let mut value_views = [ValueView::NullValue; MOST_OPERANDS];
    for operand_index in 0..ARGUMENT_COUNT as usize {
        let Some(value_view) =
            operand_items[operand_index].view_operand::<READS_TEXT>(slot_cells, constant_values)
        else {
            return false;
        };
        value_views[operand_index] = value_view;
    }
    let number_call = NumberCall {
        function_number: FUNCTION_NUMBER,
        argument_count: ARGUMENT_COUNT,
        // No value that would need a conversion is taken here.
        is_strict: false,
    };
    // Never read: no function here takes a random number.
    let mut unused_source = RandomSource::create_from_seed(0);
    let given_number = call_quick_function(
        number_call,
        #[inline(always)]
        |argument_index| value_views[argument_index as usize],
        &mut unused_source,
    );
    let given_number = match given_number {
        None => return false,
        // Only numbers are given as they are.
        Some(GivenNumber::ArgumentValue(argument_index)) => {
            GivenNumber::NumberValue(match value_views[argument_index as usize] {
                ValueView::IntegerNumber(integer_value) => {
                    NumberValue::IntegerNumber(integer_value)
                }
                ValueView::FloatNumber(float_value) => NumberValue::FloatNumber(float_value),
                _ => return false,
            })
        }
        Some(given_number) => given_number,
    };
    write_known_number(slot_cells, u32::from(target_slot), given_number)
}

#[cfg(test)]
mod direct_calls_tests {
    use super::*;

    #[test]
    fn pack_every_operand() {
        let slot_cells = [ScriptValue::IntegerNumber(5), ScriptValue::NoValue];
        let constant_values = [ScriptValue::FloatNumber(2.5)];
        let view_packed = |value_operand| {
            PackedOperand::pack_operand(value_operand)
                .expect("there is room for it")
                .view_operand::<false>(&slot_cells, &constant_values)
        };
        for whole_number in [0, 1, -1, 500, 16383, -16384] {
            assert_eq!(
                view_packed(ValueOperand::ConstantValue(whole_number)),
                Some(ValueView::IntegerNumber(whole_number))
            );
        }
        assert_eq!(
            view_packed(ValueOperand::SlotValue(0)),
            Some(ValueView::IntegerNumber(5))
        );
        assert_eq!(view_packed(ValueOperand::SlotValue(1)), None);
        assert_eq!(
            view_packed(ValueOperand::ConstantItem(0)),
            Some(ValueView::FloatNumber(2.5))
        );
        for large_operand in [
            ValueOperand::ConstantValue(16384),
            ValueOperand::ConstantValue(-16385),
            ValueOperand::ConstantValue(i64::MIN),
            ValueOperand::SlotValue(1 << 14),
            ValueOperand::ConstantItem(1 << 14),
        ] {
            assert_eq!(PackedOperand::pack_operand(large_operand), None);
        }
    }
}
