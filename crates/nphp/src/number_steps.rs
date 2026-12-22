//! The steps that loops of whole numbers are made of, in a loop of their
//! own: it has so few of them that all it needs stays in the processor's
//! registers, which the interpreter's loop has not enough of for every
//! step there is.

use super::{
    ArithmeticOperator, RandomSource, RunInstruction, ScriptValue, SmallStep, add_to_slot,
    compute_floats, compute_integers, create_number_value, is_jump_taken, read_number_pair,
    read_whole_value,
};
use crate::value_rules::NumberValue;

/// Adds a whole number to a slot's; `false`, with nothing done, for any
/// other value or a sum past them.
#[inline(always)]
fn add_whole_number(slot_cells: &mut [ScriptValue], target_slot: u32, added_number: i32) -> bool {
    match &mut slot_cells[target_slot as usize] {
        ScriptValue::IntegerNumber(target_number)
            if let Some(sum_number) = target_number.checked_add(i64::from(added_number)) =>
        {
            *target_number = sum_number;
            true
        }
        _ => false,
    }
}

/// A slot's whole number, if it has one.
#[inline(always)]
fn read_integer(slot_cells: &[ScriptValue], slot_index: u32) -> Option<i64> {
    match slot_cells[slot_index as usize] {
        ScriptValue::IntegerNumber(slot_number) => Some(slot_number),
        _ => None,
    }
}

/// Gives a slot a whole number: most have one already.
#[inline(always)]
fn write_integer(slot_cells: &mut [ScriptValue], slot_index: u32, new_number: i64) {
    match &mut slot_cells[slot_index as usize] {
        ScriptValue::IntegerNumber(slot_number) => *slot_number = new_number,
        slot_cell => replace_value(slot_cell, ScriptValue::IntegerNumber(new_number)),
    }
}

/// Gives a slot `true` or `false`: what a comparison is kept in has one
/// already.
#[inline(always)]
fn write_truth(slot_cells: &mut [ScriptValue], slot_index: u32, new_truth: bool) {
    match &mut slot_cells[slot_index as usize] {
        ScriptValue::BooleanValue(slot_truth) => *slot_truth = new_truth,
        slot_cell => replace_value(slot_cell, ScriptValue::BooleanValue(new_truth)),
    }
}

/// `+`, `-` or `*` of a whole number and `true` or `false`, which count as
/// 1 and 0 with no message; `None` for anything else.
#[inline(always)]
fn compute_truths(
    arithmetic_operator: ArithmeticOperator,
    left_value: &ScriptValue,
    right_value: &ScriptValue,
) -> Option<NumberValue> {
    if !matches!(
        arithmetic_operator,
        ArithmeticOperator::AddOperator
            | ArithmeticOperator::SubtractOperator
            | ArithmeticOperator::MultiplyOperator
    ) {
        return None;
    }
    compute_integers(
        arithmetic_operator,
        read_whole_value(left_value)?,
        read_whole_value(right_value)?,
    )
}

/// Out of the loop: the old value may be a string to free.
#[cold]
#[inline(never)]
fn replace_value(slot_cell: &mut ScriptValue, new_value: ScriptValue) {
    *slot_cell = new_value;
}

#[inline(always)]
fn write_number(slot_cells: &mut [ScriptValue], slot_index: u32, number_value: NumberValue) {
    match number_value {
        NumberValue::IntegerNumber(new_number) => {
            write_integer(slot_cells, slot_index, new_number);
        }
        NumberValue::FloatNumber(_) => {
            slot_cells[slot_index as usize] = create_number_value(number_value);
        }
    }
}

/// The quotient, rounded toward zero, and the remainder, which has the
/// left number's sign; `None` for a division by zero and for the one
/// quotient past 64 bits. Numbers that fit 32 bits without their signs
/// are divided as such: a 64-bit division takes several times as long on
/// many processors, and numbers of either sign take the same way.
#[inline(always)]
fn divide_integers(left_number: i64, right_number: i64) -> Option<(i64, i64)> {
    let (left_size, right_size) = (left_number.unsigned_abs(), right_number.unsigned_abs());
    if let (Ok(left_size), Ok(right_size)) = (u32::try_from(left_size), u32::try_from(right_size)) {
        let quotient_size = i64::from(left_size.checked_div(right_size)?);
        let remainder_size = i64::from(left_size % right_size);
        // All ones for a number below zero, else 0: `(n ^ -1) + 1` is `-n`.
        let (left_sign, right_sign) = (left_number >> 63, right_number >> 63);
        let quotient_sign = left_sign ^ right_sign;
        return Some((
            (quotient_size ^ quotient_sign) - quotient_sign,
            (remainder_size ^ left_sign) - left_sign,
        ));
    }
    Some((
        left_number.checked_div(right_number)?,
        left_number.checked_rem(right_number)?,
    ))
}

/// [`compute_integers`], with `/` and `%` by [`divide_integers`].
#[inline(always)]
fn compute_numbers(
    arithmetic_operator: ArithmeticOperator,
    left_number: i64,
    right_number: i64,
) -> Option<NumberValue> {
    match arithmetic_operator {
        ArithmeticOperator::DivideOperator => {
            let (quotient_number, remainder_number) = divide_integers(left_number, right_number)?;
            Some(if remainder_number == 0 {
                NumberValue::IntegerNumber(quotient_number)
            } else {
                NumberValue::FloatNumber(left_number as f64 / right_number as f64)
            })
        }
        ArithmeticOperator::ModuloOperator => divide_integers(left_number, right_number)
            .map(|(_, remainder_number)| NumberValue::IntegerNumber(remainder_number)),
        _ => compute_integers(arithmetic_operator, left_number, right_number),
    }
}

/// The first slot becomes the sum of the two others; `false`, with nothing
/// done, when that takes more than whole numbers or floats.
#[inline(always)]
fn add_slots(slot_cells: &mut [ScriptValue], added_slots: [u32; 3]) -> bool {
    let [target_slot, left_slot, right_slot] = added_slots;
    if let Some(left_number) = read_integer(slot_cells, left_slot)
        && let Some(right_number) = read_integer(slot_cells, right_slot)
        && let Some(sum_number) = left_number.checked_add(right_number)
    {
        write_integer(slot_cells, target_slot, sum_number);
        return true;
    }
    let Some(sum_value) = compute_floats(
        ArithmeticOperator::AddOperator,
        &slot_cells[left_slot as usize],
        &slot_cells[right_slot as usize],
    ) else {
        return false;
    };
    slot_cells[target_slot as usize] = create_number_value(sum_value);
    true
}

/// How many steps of [`run_number_steps`] a loop's turn starts with, at
/// least, for it to be worth going there.
const LEAST_NUMBER_STEPS: usize = 8;

/// Marks the ends of the loops whose turns start with many steps of
/// [`run_number_steps`]'s kinds: they go there.
pub(super) fn mark_number_loops(
    step_items: &mut [RunInstruction],
    joined_range: &core::ops::Range<usize>,
) {
    for end_index in joined_range.clone() {
        let (RunInstruction::IncrementJumpIfBelow { target_index, .. }
        | RunInstruction::IncrementJumpSlots { target_index, .. }
        | RunInstruction::StepThenLoop { target_index, .. }
        | RunInstruction::AddTwiceLoop { target_index, .. }) = step_items[end_index]
        else {
            continue;
        };
        let is_long = starts_with_numbers(step_items, target_index as usize);
        if let RunInstruction::IncrementJumpIfBelow { turns_numbers, .. }
        | RunInstruction::IncrementJumpSlots { turns_numbers, .. }
        | RunInstruction::StepThenLoop { turns_numbers, .. }
        | RunInstruction::AddTwiceLoop { turns_numbers, .. } = &mut step_items[end_index]
        {
            *turns_numbers = is_long;
        }
    }
}

/// Whether the steps from `start_index` on are all of this loop's kinds,
/// up to a loop's end or [`LEAST_NUMBER_STEPS`].
fn starts_with_numbers(step_items: &[RunInstruction], start_index: usize) -> bool {
    let mut step_index = start_index;
    for _ in 0..LEAST_NUMBER_STEPS {
        step_index = match step_items.get(step_index) {
            Some(
                RunInstruction::RandomFrom { .. }
                | RunInstruction::AddSlots { .. }
                | RunInstruction::AddConstant { .. }
                | RunInstruction::ArithmeticSlots { .. }
                | RunInstruction::CompareSlotsInto { .. }
                | RunInstruction::ArithmeticConstant { .. }
                | RunInstruction::StepAlone { .. }
                | RunInstruction::CopySlot { .. }
                | RunInstruction::JumpIfBelow { .. }
                | RunInstruction::JumpCompareNumber { .. }
                | RunInstruction::EnterLoop { .. }
                | RunInstruction::JumpCompareSlots { .. },
            ) => step_index + 1,
            Some(RunInstruction::RandomAdd { .. } | RunInstruction::AddTwice { .. }) => {
                step_index + 2
            }
            Some(&RunInstruction::AddChain { slot_count, .. }) => {
                step_index + slot_count as usize - 1
            }
            Some(&RunInstruction::CopyNumber { next_index, .. }) => next_index as usize,
            Some(
                &RunInstruction::JumpAlways { target_index }
                | &RunInstruction::CopySlotJump { target_index, .. },
            ) => target_index as usize,
            Some(
                RunInstruction::IncrementJumpIfBelow { .. }
                | RunInstruction::IncrementJumpSlots { .. }
                | RunInstruction::StepThenLoop { .. }
                | RunInstruction::AddTwiceLoop { .. },
            ) => return true,
            _ => return false,
        };
    }
    true
}

/// Runs steps from the first of `left_steps`, the end of `step_items`, up
/// to one that isn't of this loop's kinds, or whose values aren't: gives
/// that one and those after it, with nothing of it done. So it does
/// before a jump too when a script may have passed its time limit, which
/// the interpreter's loop looks at.
#[inline(never)]
pub(super) fn run_number_steps<'run>(
    slot_cells: &mut [ScriptValue],
    random_source: &mut RandomSource,
    step_items: &'run [RunInstruction],
    left_steps: &'run [RunInstruction],
) -> &'run [RunInstruction] {
    // A step at a time then: where the script stops is the interpreter's
    // loop to find.
    if crate::script_clock::is_time_pending() {
        return left_steps;
    }
    let mut step_source = random_source.clone();
    let mut left_steps = left_steps;
    'step_loop: while let [run_instruction, next_steps @ ..] = left_steps {
        /// On to the step at an index, unless the time is up.
        macro_rules! go_to {
            ($target_index:expr) => {{
                left_steps = &step_items[$target_index as usize..];
                if crate::script_clock::is_time_pending() {
                    break 'step_loop;
                }
                continue 'step_loop;
            }};
        }
        /// To the index, or on past this step: a branch, which the
        /// processor predicts (see the interpreter's `go_to_if`).
        macro_rules! go_to_if {
            ($is_taken:expr, $target_index:expr) => {{
                if $is_taken {
                    go_to!($target_index);
                }
                core::hint::cold_path();
            }};
        }
        /// On past the step after this one, which this one has run.
        macro_rules! skip_next {
            () => {{
                left_steps = &next_steps[1..];
                continue 'step_loop;
            }};
        }
        match *run_instruction {
            RunInstruction::RandomFrom {
                target_slot,
                low_value,
                range_size,
            } => {
                let picked_number = step_source.pick_from(low_value, range_size);
                write_integer(slot_cells, target_slot, picked_number);
            }
            RunInstruction::RandomAdd {
                target_slot,
                left_slot,
                random_slot,
                low_value,
                range_size,
            } => {
                let picked_number = step_source.pick_from(low_value, range_size);
                write_integer(slot_cells, random_slot, picked_number);
                // The number is picked once: another value goes on at the
                // addition.
                if let Some(left_number) = read_integer(slot_cells, left_slot)
                    && let Some(sum_number) = left_number.checked_add(picked_number)
                {
                    write_integer(slot_cells, target_slot, sum_number);
                    skip_next!();
                }
            }
            RunInstruction::AddSlots {
                target_slot,
                left_slot,
                right_slot,
            } => {
                if !add_slots(slot_cells, [target_slot, left_slot, right_slot]) {
                    break;
                }
            }
            RunInstruction::AddConstant {
                target_slot,
                left_slot,
                right_number,
                ..
            } => {
                let Some(left_number) = read_integer(slot_cells, left_slot) else {
                    break;
                };
                let Some(sum_number) = left_number.checked_add(right_number) else {
                    break;
                };
                write_integer(slot_cells, target_slot, sum_number);
            }
            RunInstruction::AddChain {
                target_slot,
                ref slot_items,
                slot_count,
                ..
            } => {
                let mut whole_sum = 0i64;
                for &added_slot in &slot_items[..slot_count as usize] {
                    let Some(added_number) = read_integer(slot_cells, added_slot) else {
                        break 'step_loop;
                    };
                    let Some(sum_number) = whole_sum.checked_add(added_number) else {
                        break 'step_loop;
                    };
                    whole_sum = sum_number;
                }
                write_integer(slot_cells, target_slot, whole_sum);
                left_steps = &next_steps[slot_count as usize - 2..];
                continue;
            }
            RunInstruction::ArithmeticSlots {
                arithmetic_operator,
                target_slot,
                left_slot,
                right_slot,
            } => {
                let number_value = if let Some(left_number) = read_integer(slot_cells, left_slot)
                    && let Some(right_number) = read_integer(slot_cells, right_slot)
                {
                    compute_numbers(arithmetic_operator, left_number, right_number)
                } else {
                    let (left_value, right_value) = (
                        &slot_cells[left_slot as usize],
                        &slot_cells[right_slot as usize],
                    );
                    compute_floats(arithmetic_operator, left_value, right_value)
                        .or_else(|| compute_truths(arithmetic_operator, left_value, right_value))
                };
                let Some(number_value) = number_value else {
                    break;
                };
                write_number(slot_cells, target_slot, number_value);
            }
            RunInstruction::CompareSlotsInto {
                true_mask,
                target_slot,
                left_slot,
                right_slot,
                ..
            } => {
                let Some((left_number, right_number)) = read_number_pair(
                    &slot_cells[left_slot as usize],
                    &slot_cells[right_slot as usize],
                ) else {
                    break;
                };
                write_truth(
                    slot_cells,
                    target_slot,
                    is_jump_taken(true_mask, left_number, right_number),
                );
            }
            RunInstruction::ArithmeticConstant {
                arithmetic_operator,
                target_slot,
                left_slot,
                right_number,
            } => {
                let Some(left_number) = read_integer(slot_cells, left_slot) else {
                    break;
                };
                let Some(number_value) =
                    compute_numbers(arithmetic_operator, left_number, right_number)
                else {
                    break;
                };
                write_number(slot_cells, target_slot, number_value);
            }
            RunInstruction::AddTwice {
                first_slot,
                first_number,
                second_slot,
                second_number,
            } => {
                if !add_whole_number(slot_cells, first_slot, first_number) {
                    break;
                }
                if !add_whole_number(slot_cells, second_slot, second_number) {
                    // The second step, as it is, in the interpreter's loop.
                    left_steps = next_steps;
                    break;
                }
                skip_next!();
            }
            RunInstruction::StepAlone {
                step_direction,
                variable_slot,
            } => {
                let Some(old_number) = read_integer(slot_cells, variable_slot) else {
                    break;
                };
                let step_size = match step_direction {
                    super::StepDirection::StepUp => 1,
                    super::StepDirection::StepDown => -1,
                };
                let Some(new_number) = old_number.checked_add(step_size) else {
                    break;
                };
                write_integer(slot_cells, variable_slot, new_number);
            }
            RunInstruction::CopyNumber {
                target_slot,
                copied_number,
                next_index,
            } => {
                write_integer(slot_cells, target_slot, copied_number);
                left_steps = &step_items[next_index as usize..];
                continue;
            }
            RunInstruction::CopySlot {
                target_slot,
                source_slot,
            } => {
                let Some(copied_number) = read_integer(slot_cells, source_slot) else {
                    break;
                };
                write_integer(slot_cells, target_slot, copied_number);
            }
            RunInstruction::CopySlotJump {
                target_slot,
                source_slot,
                target_index,
            } => {
                let Some(copied_number) = read_integer(slot_cells, source_slot) else {
                    break;
                };
                write_integer(slot_cells, target_slot, copied_number);
                go_to!(target_index)
            }
            RunInstruction::JumpAlways { target_index } => go_to!(target_index),
            RunInstruction::JumpIfBelow {
                variable_slot,
                limit_value,
                target_index,
            } => {
                let Some(variable_number) = read_integer(slot_cells, variable_slot) else {
                    break;
                };
                go_to_if!(variable_number < limit_value, target_index);
            }
            RunInstruction::JumpCompareNumber {
                jump_mask,
                variable_slot,
                right_number,
                target_index,
                ..
            } => {
                let Some(left_number) = read_integer(slot_cells, variable_slot) else {
                    break;
                };
                go_to_if!(
                    is_jump_taken(jump_mask, left_number, right_number),
                    target_index
                );
            }
            RunInstruction::EnterLoop {
                compare_test,
                left_slot,
                right_value,
                test_index,
            } => match right_value.test_numbers(slot_cells, left_slot, compare_test.jump_mask) {
                Some(true) => {}
                Some(false) => go_to!(test_index + 1),
                None => break,
            },
            RunInstruction::JumpCompareSlots {
                jump_mask,
                left_slot,
                right_slot,
                target_index,
                ..
            } => {
                let Some((left_number, right_number)) = read_number_pair(
                    &slot_cells[left_slot as usize],
                    &slot_cells[right_slot as usize],
                ) else {
                    break;
                };
                go_to_if!(
                    is_jump_taken(jump_mask, left_number, right_number),
                    target_index
                );
            }
            RunInstruction::IncrementJumpIfBelow {
                variable_slot,
                limit_value,
                target_index,
                compare_index,
                ..
            } => {
                let Some(old_number) = read_integer(slot_cells, variable_slot) else {
                    break;
                };
                if old_number == i64::MAX {
                    break;
                }
                write_integer(slot_cells, variable_slot, old_number + 1);
                go_to_if!(old_number + 1 < limit_value, target_index);
                go_to!(compare_index + 1)
            }
            RunInstruction::IncrementJumpSlots {
                variable_slot,
                limit_slot,
                target_index,
                compare_index,
                ..
            } => {
                let Some(old_number) = read_integer(slot_cells, variable_slot) else {
                    break;
                };
                let Some(limit_number) = read_integer(slot_cells, limit_slot) else {
                    break;
                };
                if old_number == i64::MAX || variable_slot == limit_slot {
                    break;
                }
                write_integer(slot_cells, variable_slot, old_number + 1);
                go_to_if!(old_number + 1 < limit_number, target_index);
                go_to!(compare_index + 1)
            }
            RunInstruction::StepThenLoop {
                step_slot,
                variable_slot,
                limit_value,
                target_index,
                compare_index,
                ..
            } => {
                let Some(step_number) = read_integer(slot_cells, step_slot) else {
                    break;
                };
                let Some(old_number) = read_integer(slot_cells, variable_slot) else {
                    break;
                };
                if step_number == i64::MAX || old_number == i64::MAX {
                    break;
                }
                write_integer(slot_cells, step_slot, step_number + 1);
                write_integer(slot_cells, variable_slot, old_number + 1);
                go_to_if!(old_number + 1 < limit_value, target_index);
                go_to!(compare_index + 1)
            }
            RunInstruction::AddTwiceLoop {
                first_slot,
                first_number,
                second_slot,
                second_number,
                variable_slot,
                loop_limit,
                target_index,
                end_index,
                ..
            } => {
                if !add_to_slot(slot_cells, first_slot, first_number) {
                    break;
                }
                if !add_to_slot(slot_cells, second_slot, second_number) {
                    core::hint::cold_path();
                    left_steps = next_steps;
                    continue;
                }
                let Some(loop_number) = read_integer(slot_cells, variable_slot) else {
                    go_to!(end_index - 1)
                };
                let Some(limit_number) = loop_limit.read_limit(slot_cells) else {
                    go_to!(end_index - 1)
                };
                go_to_if!(loop_number < limit_number, target_index);
                go_to!(end_index)
            }
            RunInstruction::JumpLoopEnd {
                compare_test,
                is_turning: false,
                left_slot,
                right_value,
                then_step,
                else_step,
                else_index,
                loop_end_index,
            } => {
                let Some(is_taken) =
                    right_value.test_numbers(slot_cells, left_slot, compare_test.jump_mask)
                else {
                    break;
                };
                // What the `if` or its `else` does: its own steps, nothing,
                // or a small step, run out of this loop so that it takes
                // none of the registers the other steps keep their values in.
                match (is_taken, if is_taken { else_step } else { then_step }) {
                    (true, SmallStep::OtherSteps) => go_to!(else_index),
                    (false, SmallStep::OtherSteps) => {}
                    (_, SmallStep::NoStep) => go_to!(loop_end_index),
                    (_, small_step) => {
                        if run_small_step(slot_cells, small_step) {
                            go_to!(loop_end_index);
                        }
                        // A value of another type: its own steps run it.
                        if is_taken {
                            go_to!(else_index);
                        }
                    }
                }
            }
            _ => break,
        }
        left_steps = next_steps;
    }
    *random_source = step_source;
    left_steps
}

/// [`SmallStep::run_step`], kept out of [`run_number_steps`]: inlined
/// there, it took registers from every step, which then kept their
/// values on the stack.
#[inline(never)]
fn run_small_step(slot_cells: &mut [ScriptValue], small_step: SmallStep) -> bool {
    small_step.run_step(slot_cells)
}
