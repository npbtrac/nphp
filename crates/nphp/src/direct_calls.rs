//! Calls of the functions on numbers in the loop of numbers
//! (`number_steps.rs`): each function there has a routine of its own, which
//! the step has the address of, so that a call picks no function while it
//! runs. The rules are `number_functions.rs`'s quick ones, with the
//! function's number a constant; for a value they don't know a routine
//! does nothing, and the interpreter's loop makes the call.

use super::{ScriptValue, ValueOperand, number_steps, write_known_number};
use crate::number_functions::{
    GivenNumber, NumberCall, call_quick_function, find_usual_float, has_usual_form,
};
use crate::random_source::RandomSource;
use crate::value_rules::float_power::convert_whole;
use crate::value_rules::*;

/// The most values a routine takes.
pub(super) const MOST_OPERANDS: usize = 3;
/// In a [`PackedOperand`]: a number written in the script, in the other
/// 15 bits.
const NUMBER_MARK: u16 = 1 << 15;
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

    /// The slot whose value it is; `None` for a value written in the
    /// script.
    pub(super) fn find_slot(self) -> Option<u16> {
        (self.0 < CONSTANT_MARK).then_some(self.0)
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
pub(super) struct CallPlace {
    pub(super) target_slot: u16,
    pub(super) operand_items: [PackedOperand; MOST_OPERANDS],
}

type CallRoutine = fn(&mut [ScriptValue], &[ScriptValue], &CallPlace) -> bool;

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

    #[inline(always)]
    pub(super) fn run_call(
        self,
        slot_cells: &mut [ScriptValue],
        constant_values: &[ScriptValue],
        call_place: &CallPlace,
    ) -> bool {
        (self.0)(slot_cells, constant_values, call_place)
    }
}

/// Whether a function's quick rules know strings.
const fn reads_text(function_number: i64) -> bool {
    matches!(
        function_number,
        READ_BINARY_FUNCTION | READ_HEX_FUNCTION | READ_OCTAL_FUNCTION | CONVERT_BASE_FUNCTION
    )
}

/// The routine of one function with that many values: a float function's
/// usual numbers here, with nothing to keep for a call, the others in
/// [`call_with_rules`].
fn call_directly<const FUNCTION_NUMBER: i64, const ARGUMENT_COUNT: u32, const READS_TEXT: bool>(
    slot_cells: &mut [ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &CallPlace,
) -> bool {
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
    ) && let Some(target_cell) = slot_cells.get_mut(usize::from(call_place.target_slot))
        && !matches!(target_cell, ScriptValue::TextString(_))
    {
        number_steps::replace_value(target_cell, ScriptValue::FloatNumber(given_float));
        return true;
    }
    call_out_of_line::<FUNCTION_NUMBER, ARGUMENT_COUNT, READS_TEXT>(
        slot_cells,
        constant_values,
        call_place,
    )
}

/// What a function of [`has_usual_form`] gives for its usual numbers.
#[inline(always)]
fn compute_usual_call<const FUNCTION_NUMBER: i64, const ARGUMENT_COUNT: u32>(
    slot_cells: &[ScriptValue],
    constant_values: &[ScriptValue],
    call_place: &CallPlace,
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
    call_place: &CallPlace,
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
    call_place: &CallPlace,
) -> bool {
    let CallPlace {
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
