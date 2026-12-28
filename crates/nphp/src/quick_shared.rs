//! The quick ways of interpreter mode for variables used with `&`
//! ([`super::shared_steps`]): several steps as one, whole numbers with no
//! look at any other type, and loops by reference that need none. Code
//! from `eval` in a compiled program goes without them: there they would
//! only make every such program larger.

use super::{ScriptInterpreter, *};

impl ScriptInterpreter<'_> {
    /// The start of a loop whose turns need no reference
    /// ([`CodeInstruction::StartPlainWalk`]), up to the turn that goes on at
    /// `next_index`; `false` for one whose turns are the ordinary ones.
    pub(super) fn start_plain_walk(
        &mut self,
        [list_slot, walked_slot, plain_slot]: [u32; 3],
        read_slots: [u32; crate::script_bytecode::MAX_PLAIN_READS],
        next_index: usize,
    ) -> bool {
        let has_numbers = read_slots
            .into_iter()
            .take_while(|&read_slot| read_slot != NO_RESULT_SLOT)
            .all(|read_slot| self.slot_cells[read_slot as usize].is_number());
        let is_started = has_numbers
            && matches!(
                self.slot_cells[list_slot as usize + 1],
                ScriptValue::IntegerNumber(_)
            );
        match is_started
            .then(|| &mut self.slot_cells[walked_slot as usize])
            .and_then(crate::walk_records::start_plain_walk)
        {
            Some(first_number) => {
                self.write_slot(plain_slot, first_number);
                self.write_integer(list_slot, 0);
                let instruction_items =
                    &self.bytecode_program.block_items[self.running_block].instruction_items;
                if let Some(whole_body) =
                    WholeBody::read_body(&instruction_items[next_index..], plain_slot)
                {
                    whole_body.turn_elements(&mut self.slot_cells, [list_slot, walked_slot]);
                }
            }
            None => return false,
        }
        true
    }

    /// The step before `next_index`, as it was before one took its place.
    #[cold]
    #[inline(never)]
    pub(super) fn run_replaced_step(
        &mut self,
        next_index: usize,
    ) -> Result<usize, InstructionFailure> {
        let code_instruction =
            self.bytecode_program.block_items[self.running_block].instruction_items[next_index - 1];
        self.run_general_step(code_instruction, next_index)
    }

    /// After the last turn with no reference
    /// ([`CodeInstruction::TurnPlainWalk`]).
    #[inline(never)]
    pub(super) fn end_plain_walk(
        &mut self,
        [list_slot, walked_slot, value_slot]: [u32; 3],
    ) -> Result<(), InstructionFailure> {
        let [
            ScriptValue::IntegerNumber(place_number),
            ScriptValue::IntegerNumber(record_number),
        ] = self.slot_cells[list_slot as usize..][..2]
        else {
            unreachable!("such a loop has a place and a record");
        };
        // Safety: the slot has the record of the loop, which goes on.
        let shared_value = unsafe {
            crate::walk_records::end_plain_walk(
                record_number as u64,
                &mut self.slot_cells[walked_slot as usize],
                place_number as usize,
            )
        }
        .ok_or_else(create_text_failure)?;
        self.write_slot(value_slot, ScriptValue::SharedValue(shared_value));
        Ok(())
    }
}

/// How many slots and numbers written in the script a [`WholeBody`] has at
/// most, and how many steps.
const MOST_WHOLE_VALUES: usize = 8;
const MOST_WHOLE_STEPS: usize = 8;

/// A step of a [`WholeBody`]: `target = left <operator> right`, each a
/// place in its values.
#[derive(Clone, Copy)]
struct WholeStep {
    whole_operator: WholeOperator,
    target_place: u8,
    left_place: u8,
    right_place: u8,
}

#[derive(Clone, Copy)]
enum WholeOperator {
    AddNumbers,
    SubtractSecond,
    MultiplyBoth,
    CopyFirst,
}

/// Where a [`WholeBody`]'s value comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WholeSource {
    WrittenNumber(i64),
    /// A slot; whether its number is read before the turn gives it one.
    ReadSlot(u32),
    MadeSlot(u32),
}

/// The turns of a [`CodeInstruction::StartPlainWalk`] with no jump in
/// them, for whole numbers: the loop over the elements runs here, and not
/// a step at a time.
struct WholeBody {
    /// The first is the element.
    source_items: [WholeSource; MOST_WHOLE_VALUES],
    source_count: usize,
    step_items: [WholeStep; MOST_WHOLE_STEPS],
    step_count: usize,
}

impl WholeBody {
    /// The steps up to the [`CodeInstruction::TurnPlainWalk`]; `None` when
    /// they are others, or more than fit.
    fn read_body(body_items: &[CodeInstruction], plain_slot: u32) -> Option<WholeBody> {
        let mut whole_body = WholeBody {
            source_items: [WholeSource::ReadSlot(plain_slot); MOST_WHOLE_VALUES],
            source_count: 1,
            step_items: [WholeStep {
                whole_operator: WholeOperator::CopyFirst,
                target_place: 0,
                left_place: 0,
                right_place: 0,
            }; MOST_WHOLE_STEPS],
            step_count: 0,
        };
        for &code_instruction in body_items {
            let (whole_operator, target_slot, left_operand, right_operand) = match code_instruction
            {
                CodeInstruction::TurnPlainWalk { .. } => return Some(whole_body),
                CodeInstruction::ArithmeticValue {
                    arithmetic_operator,
                    target_slot,
                    left_operand,
                    right_operand,
                } => {
                    let whole_operator = match arithmetic_operator {
                        ArithmeticOperator::AddOperator => WholeOperator::AddNumbers,
                        ArithmeticOperator::SubtractOperator => WholeOperator::SubtractSecond,
                        ArithmeticOperator::MultiplyOperator => WholeOperator::MultiplyBoth,
                        _ => return None,
                    };
                    (whole_operator, target_slot, left_operand, right_operand)
                }
                CodeInstruction::StepSlot {
                    variable_slot,
                    step_direction,
                } => (
                    match step_direction {
                        StepDirection::StepUp => WholeOperator::AddNumbers,
                        StepDirection::StepDown => WholeOperator::SubtractSecond,
                    },
                    variable_slot,
                    ValueOperand::SlotValue(variable_slot),
                    ValueOperand::ConstantValue(1),
                ),
                CodeInstruction::CopyValue {
                    target_slot,
                    source_operand,
                } => (
                    WholeOperator::CopyFirst,
                    target_slot,
                    source_operand,
                    source_operand,
                ),
                _ => return None,
            };
            let whole_step = WholeStep {
                whole_operator,
                left_place: whole_body.find_operand(left_operand)?,
                right_place: whole_body.find_operand(right_operand)?,
                target_place: whole_body.find_place(WholeSource::MadeSlot(target_slot))?,
            };
            *whole_body.step_items.get_mut(whole_body.step_count)? = whole_step;
            whole_body.step_count += 1;
        }
        None
    }

    fn find_operand(&mut self, value_operand: ValueOperand) -> Option<u8> {
        self.find_place(match value_operand {
            ValueOperand::SlotValue(slot_index) => WholeSource::ReadSlot(slot_index),
            ValueOperand::ConstantValue(whole_number) => WholeSource::WrittenNumber(whole_number),
            ValueOperand::ConstantItem(_) => return None,
        })
    }

    /// The place of a value, a new one for one that has none.
    fn find_place(&mut self, whole_source: WholeSource) -> Option<u8> {
        let is_same = |known_source: &WholeSource| match (*known_source, whole_source) {
            (
                WholeSource::ReadSlot(known_slot) | WholeSource::MadeSlot(known_slot),
                WholeSource::ReadSlot(slot_index) | WholeSource::MadeSlot(slot_index),
            ) => known_slot == slot_index,
            (known_source, whole_source) => known_source == whole_source,
        };
        let known_items = &self.source_items[..self.source_count];
        let source_place = match known_items.iter().position(is_same) {
            Some(source_place) => source_place,
            None => {
                *self.source_items.get_mut(self.source_count)? = whole_source;
                self.source_count += 1;
                self.source_count - 1
            }
        };
        Some(source_place as u8)
    }

    /// Runs turns, from the first element on, while they have whole numbers
    /// only and there is another element after them, one whole number too:
    /// the loop goes on with the turn of that one.
    #[inline(never)]
    fn turn_elements(&self, slot_cells: &mut [ScriptValue], [list_slot, walked_slot]: [u32; 2]) {
        let mut whole_values = [0; MOST_WHOLE_VALUES];
        for (whole_value, &whole_source) in whole_values.iter_mut().zip(self.find_sources()) {
            *whole_value = match whole_source {
                WholeSource::WrittenNumber(whole_number) => whole_number,
                WholeSource::MadeSlot(_) => 0,
                WholeSource::ReadSlot(slot_index) => match slot_cells[slot_index as usize] {
                    ScriptValue::IntegerNumber(slot_number) => slot_number,
                    _ => return,
                },
            };
        }
        let ScriptValue::ArrayItems(walked_array) = &mut slot_cells[walked_slot as usize] else {
            return;
        };
        let Some(place_items) = walked_array.find_unshared_items() else {
            return;
        };
        // The counters wait for the end; the other steps run each turn.
        let mut turned_steps = self.step_items;
        let mut turned_step_count = 0;
        let mut counter_steps = self.step_items;
        let mut counter_count = 0;
        for &whole_step in &self.step_items[..self.step_count] {
            if self.is_counter(whole_step)
                && count_turns(&whole_values, whole_step, place_items.len()).is_some()
            {
                counter_steps[counter_count] = whole_step;
                counter_count += 1;
            } else {
                turned_steps[turned_step_count] = whole_step;
                turned_step_count += 1;
            }
        }
        let step_items = &turned_steps[..turned_step_count];
        // What each step takes the place of, for a turn that ends early.
        let mut replaced_values = [0; MOST_WHOLE_STEPS];
        let turned_count = turn_whole_numbers(place_items, |element_number, next_number| {
            whole_values[0] = element_number;
            for (step_place, whole_step) in step_items.iter().enumerate() {
                let [left_number, right_number] = [whole_step.left_place, whole_step.right_place]
                    .map(|value_place| whole_values[usize::from(value_place) % MOST_WHOLE_VALUES]);
                let made_number = match whole_step.whole_operator {
                    WholeOperator::AddNumbers => left_number.checked_add(right_number),
                    WholeOperator::SubtractSecond => left_number.checked_sub(right_number),
                    WholeOperator::MultiplyBoth => left_number.checked_mul(right_number),
                    WholeOperator::CopyFirst => Some(left_number),
                };
                let whole_value =
                    &mut whole_values[usize::from(whole_step.target_place) % MOST_WHOLE_VALUES];
                let Some(made_number) = made_number else {
                    for (whole_step, &replaced_value) in
                        step_items[..step_place].iter().zip(&replaced_values).rev()
                    {
                        whole_values[usize::from(whole_step.target_place)] = replaced_value;
                    }
                    whole_values[0] = element_number;
                    return None;
                };
                replaced_values[step_place % MOST_WHOLE_STEPS] = *whole_value;
                *whole_value = made_number;
            }
            let turned_number = whole_values[0];
            whole_values[0] = next_number;
            Some(turned_number)
        });
        if turned_count == 0 {
            return;
        }
        for &counter_step in &counter_steps[..counter_count] {
            if let Some(counted_number) = count_turns(&whole_values, counter_step, turned_count) {
                whole_values[usize::from(counter_step.target_place)] = counted_number;
            }
        }
        for (&whole_value, &whole_source) in whole_values.iter().zip(self.find_sources()) {
            if let WholeSource::ReadSlot(slot_index) | WholeSource::MadeSlot(slot_index) =
                whole_source
            {
                slot_cells[slot_index as usize].put_whole(whole_value);
            }
        }
        slot_cells[list_slot as usize].put_whole(turned_count as i64);
    }

    /// Whether the step adds the same number to a variable in each turn,
    /// and no other step has to do with that variable: `$count++`.
    fn is_counter(&self, whole_step: WholeStep) -> bool {
        let WholeStep {
            whole_operator: WholeOperator::AddNumbers | WholeOperator::SubtractSecond,
            target_place,
            left_place,
            right_place,
        } = whole_step
        else {
            return false;
        };
        let step_items = &self.step_items[..self.step_count];
        let count_steps = |is_counted: &dyn Fn(&WholeStep) -> bool| {
            step_items.iter().filter(|&step| is_counted(step)).count()
        };
        target_place == left_place
            && target_place != right_place
            // The first is the element, another one in each turn.
            && target_place != 0
            && right_place != 0
            && count_steps(&|step| step.target_place == right_place) == 0
            && count_steps(&|step| {
                [step.target_place, step.left_place, step.right_place].contains(&target_place)
            }) == 1
    }

    fn find_sources(&self) -> &[WholeSource] {
        &self.source_items[..self.source_count]
    }
}

/// What a counter ([`WholeBody::is_counter`]) is after so many turns; `None`
/// when one of them gives no whole number: they go one way, so that the last
/// one would too.
fn count_turns(
    whole_values: &[i64; MOST_WHOLE_VALUES],
    counter_step: WholeStep,
    turn_count: usize,
) -> Option<i64> {
    let [first_number, added_number] = [counter_step.left_place, counter_step.right_place]
        .map(|value_place| whole_values[usize::from(value_place)]);
    let changed_number = added_number.checked_mul(turn_count as i64)?;
    match counter_step.whole_operator {
        WholeOperator::SubtractSecond => first_number.checked_sub(changed_number),
        _ => first_number.checked_add(changed_number),
    }
}

/// Gives each of `place_items`, from the first on, what `turn_element` makes
/// of it and the next one, while both are whole numbers, it gives one (it
/// changes nothing otherwise) and there is time: how many it gave.
#[inline(always)]
fn turn_whole_numbers(
    place_items: &mut [ScriptValue],
    mut turn_element: impl FnMut(i64, i64) -> Option<i64>,
) -> usize {
    let Some(&ScriptValue::IntegerNumber(mut element_number)) = place_items.first() else {
        return 0;
    };
    let mut turned_count = 0;
    while let Some(&ScriptValue::IntegerNumber(next_number)) = place_items.get(turned_count + 1)
        && !crate::script_clock::is_time_pending()
        && let Some(turned_number) = turn_element(element_number, next_number)
    {
        element_number = next_number;
        place_items[turned_count] = ScriptValue::IntegerNumber(turned_number);
        turned_count += 1;
    }
    turned_count
}

/// The end of a turn with no reference
/// ([`CodeInstruction::TurnPlainWalk`]): whether there is another.
#[inline(always)]
pub(super) fn turn_plain_walk(
    slot_cells: &mut [ScriptValue],
    [list_slot, walked_slot, plain_slot]: [u32; 3],
) -> bool {
    let Ok([list_cell, walked_cell, plain_cell]) = slot_cells.get_disjoint_mut([
        list_slot as usize,
        walked_slot as usize,
        plain_slot as usize,
    ]) else {
        return false;
    };
    let (ScriptValue::IntegerNumber(place_number), ScriptValue::ArrayItems(walked_array)) =
        (list_cell, walked_cell)
    else {
        return false;
    };
    let place_index = *place_number as usize;
    let next_number = walked_array.read_place_number(place_index + 1);
    let Some(next_number) = next_number else {
        // Once more does no harm, from the interpreter's own loop.
        walked_array.write_place_number(place_index, plain_cell.clone());
        return false;
    };
    // Both are numbers: nothing to let go of.
    walked_array.write_place_number(place_index, core::mem::replace(plain_cell, next_number));
    *place_number += 1;
    true
}

/// Puts what `find_number` makes of the whole number in a reference in its
/// place; `false`, with nothing done, for another value or no result.
#[inline(always)]
pub(super) fn replace_shared_number(
    shared_value: &ReferenceValue,
    find_number: impl FnOnce(i64) -> Option<i64>,
) -> bool {
    // Safety: nothing looks at the value while it changes, and a whole
    // number has nothing to let go of.
    let ItemValue::IntegerNumber(held_number) = (unsafe { &mut *shared_value.find_value_mut() })
    else {
        return false;
    };
    let Some(new_number) = find_number(*held_number) else {
        return false;
    };
    *held_number = new_number;
    true
}

/// A sum, a difference or a product that is a whole number.
#[inline(always)]
pub(super) fn compute_whole_number(
    arithmetic_operator: ArithmeticOperator,
    left_number: i64,
    right_number: i64,
) -> Option<i64> {
    match arithmetic_operator {
        ArithmeticOperator::AddOperator => left_number.checked_add(right_number),
        ArithmeticOperator::SubtractOperator => left_number.checked_sub(right_number),
        ArithmeticOperator::MultiplyOperator => left_number.checked_mul(right_number),
        _ => None,
    }
}

/// The whole number of a variable used with `&`: in its reference, or its
/// own, when it has none yet.
#[inline(always)]
pub(super) fn read_shared_number(slot_cells: &[ScriptValue], shared_slot: u32) -> Option<i64> {
    match slot_cells.get(shared_slot as usize)? {
        ScriptValue::SharedValue(shared_value) => match shared_value.find_value() {
            ItemValue::IntegerNumber(shared_number) => Some(*shared_number),
            _ => None,
        },
        ScriptValue::IntegerNumber(own_number) => Some(*own_number),
        _ => None,
    }
}

/// Whether a slot has a reference that something else has too: one from
/// `first_slot` on whose bit of `slot_bits` is set. A slot whose reference
/// nothing else has gets its value.
#[inline(always)]
pub(super) fn has_shared_slot(
    slot_cells: &mut [ScriptValue],
    first_slot: u32,
    mut slot_bits: u64,
) -> bool {
    let near_cells = &mut slot_cells[first_slot as usize..];
    while slot_bits != 0 {
        let slot_cell = near_cells.get_mut(slot_bits.trailing_zeros() as usize);
        if let Some(slot_cell @ ScriptValue::SharedValue(_)) = slot_cell {
            let held_value = core::mem::replace(slot_cell, ScriptValue::NoValue);
            *slot_cell = held_value.settle_reference();
            if let ScriptValue::SharedValue(_) = slot_cell {
                return true;
            }
        }
        slot_bits &= slot_bits - 1;
    }
    false
}

/// Puts a slot's whole number over the one a variable used with `&` has, in
/// its reference or its own; `false`, with nothing done, for any other
/// values.
#[inline(always)]
pub(super) fn write_shared_number(
    slot_cells: &mut [ScriptValue],
    shared_slot: u32,
    source_slot: u32,
) -> bool {
    let Some(&ScriptValue::IntegerNumber(new_number)) = slot_cells.get(source_slot as usize) else {
        return false;
    };
    match slot_cells.get_mut(shared_slot as usize) {
        Some(ScriptValue::SharedValue(shared_value)) => {
            replace_shared_number(shared_value, |_| Some(new_number))
        }
        Some(ScriptValue::IntegerNumber(own_number)) => {
            *own_number = new_number;
            true
        }
        _ => false,
    }
}

/// A [`RunInstruction::ChangeShared`] of whole numbers; `false`, with
/// nothing done, for any other values and for a result that is none.
#[inline(always)]
pub(super) fn change_shared_number(
    slot_cells: &mut [ScriptValue],
    arithmetic_operator: ArithmeticOperator,
    [shared_slot, right_slot]: [u32; 2],
    right_number: i64,
) -> bool {
    let right_number = match slot_cells.get(right_slot as usize) {
        Some(ScriptValue::IntegerNumber(right_number)) => *right_number,
        None if right_slot == NO_RESULT_SLOT => right_number,
        _ => return false,
    };
    let find_number =
        |left_number: i64| compute_whole_number(arithmetic_operator, left_number, right_number);
    match slot_cells.get_mut(shared_slot as usize) {
        Some(ScriptValue::SharedValue(shared_value)) => {
            replace_shared_number(shared_value, find_number)
        }
        Some(ScriptValue::IntegerNumber(own_number)) => match find_number(*own_number) {
            Some(new_number) => {
                *own_number = new_number;
                true
            }
            None => false,
        },
        _ => false,
    }
}

/// Adds a whole number to the one a slot has: `false`, with nothing done,
/// for any other value and for a sum that is no whole number.
#[inline(always)]
pub(super) fn add_to_total(
    slot_cells: &mut [ScriptValue],
    total_slot: u32,
    added_number: i64,
) -> bool {
    if let Some(ScriptValue::IntegerNumber(total_number)) = slot_cells.get_mut(total_slot as usize)
        && let Some(new_number) = total_number.checked_add(added_number)
    {
        *total_number = new_number;
        return true;
    }
    false
}

/// `$result = &$container[<key>]` of an element that is a reference:
/// `false`, with nothing done, for any other. With `ends_key` the slot of
/// the key, a whole number then, has no value after.
#[inline(always)]
pub(super) fn take_shared_element(
    slot_cells: &mut [ScriptValue],
    [result_slot, container_slot, key_slot]: [u32; 3],
    key_number: i64,
    ends_key: bool,
) -> bool {
    let key_number = if key_slot == NO_RESULT_SLOT {
        key_number
    } else {
        match slot_cells.get(key_slot as usize) {
            Some(&ScriptValue::IntegerNumber(key_number)) => key_number,
            _ => return false,
        }
    };
    let Some(ScriptValue::ArrayItems(container_array)) = slot_cells.get(container_slot as usize)
    else {
        return false;
    };
    let Some(shared_value) = container_array.find_shared_element(key_number) else {
        return false;
    };
    slot_cells[result_slot as usize] = ScriptValue::SharedValue(shared_value);
    if ends_key && let Some(key_cell) = slot_cells.get_mut(key_slot as usize) {
        key_cell.put_unset();
    }
    true
}

/// What two whole numbers in references give.
#[inline(always)]
pub(super) fn compute_shared_numbers(
    slot_cells: &[ScriptValue],
    arithmetic_operator: ArithmeticOperator,
    [left_slot, right_slot]: [u32; 2],
) -> Option<i64> {
    let left_number = read_shared_number(slot_cells, left_slot)?;
    let right_number = read_shared_number(slot_cells, right_slot)?;
    compute_whole_number(arithmetic_operator, left_number, right_number)
}

/// Makes the steps for elements and variables that are references already:
/// [`RunInstruction::TakeElement`] and [`RunInstruction::ComputeShared`].
fn choose_shared_steps(run_instruction_items: &mut [RunInstruction], joined_range: &Range<usize>) {
    for step_index in joined_range.clone() {
        let chosen_step = match run_instruction_items[step_index..] {
            [
                RunInstruction::ItemStep(CodeInstruction::ChangePath {
                    result_slot,
                    container_slot,
                    path_action: PathAction::TakeReference,
                    key_count: 1,
                    ..
                }),
                RunInstruction::GeneralStep(CodeInstruction::PathKey {
                    key_operand: Some(key_operand),
                }),
                ref later_steps @ ..,
            ] if result_slot != NO_RESULT_SLOT => {
                let (key_slot, key_number) = match key_operand {
                    ValueOperand::SlotValue(key_slot) => (key_slot, 0),
                    ValueOperand::ConstantValue(key_number) => (NO_RESULT_SLOT, key_number),
                    ValueOperand::ConstantItem(_) => continue,
                };
                RunInstruction::TakeElement {
                    result_slot,
                    container_slot,
                    key_slot,
                    key_number,
                    ends_key: step_index + 2 < joined_range.end
                        && ![result_slot, container_slot, NO_RESULT_SLOT].contains(&key_slot)
                        && later_steps
                            .first()
                            .is_some_and(|later_step| ends_slot(later_step, key_slot)),
                }
            }
            [
                RunInstruction::GeneralStep(CodeInstruction::ReadShared {
                    target_slot: first_target,
                    variable_slot: left_slot,
                    is_quiet: false,
                    is_taken: false,
                    ..
                }),
                RunInstruction::GeneralStep(CodeInstruction::ReadShared {
                    target_slot: second_target,
                    variable_slot: right_slot,
                    is_quiet: false,
                    is_taken: false,
                    ..
                }),
                ref later_steps @ ..,
            ] => {
                let Some(&first_step) = later_steps.first() else {
                    continue;
                };
                let Some((arithmetic_operator, target_slot, operand_slots)) =
                    read_slot_sum(first_step)
                else {
                    continue;
                };
                if operand_slots != [first_target, second_target]
                    || first_target == second_target
                    || !ends_values(&later_steps[1..], [first_target, second_target])
                {
                    continue;
                }
                // `$total += $left + $right`: the total's step comes next.
                let total_slot = match later_steps.get(1) {
                    Some(&RunInstruction::AddSlots {
                        target_slot: total_slot,
                        left_slot: added_slot,
                        right_slot: sum_slot,
                    }) if total_slot == added_slot
                        && sum_slot == target_slot
                        && step_index + 3 < joined_range.end
                        && ![target_slot, first_target, second_target].contains(&total_slot) =>
                    {
                        total_slot
                    }
                    _ => NO_RESULT_SLOT,
                };
                // The two values were not made: nothing ends them.
                let mut after_index = step_index + 3 + usize::from(total_slot != NO_RESULT_SLOT);
                for ended_slot in [first_target, second_target] {
                    if after_index < joined_range.end
                        && ends_slot(&run_instruction_items[after_index], ended_slot)
                    {
                        after_index += 1;
                    }
                }
                RunInstruction::ComputeShared {
                    arithmetic_operator,
                    target_slot,
                    left_slot,
                    right_slot,
                    total_slot,
                    after_index: after_index as u32,
                }
            }
            _ => continue,
        };
        run_instruction_items[step_index] = chosen_step;
    }
}

/// `target = $left <operator> $right`.
fn read_slot_sum(run_instruction: RunInstruction) -> Option<(ArithmeticOperator, u32, [u32; 2])> {
    match run_instruction {
        RunInstruction::AddSlots {
            target_slot,
            left_slot,
            right_slot,
        } => Some((
            ArithmeticOperator::AddOperator,
            target_slot,
            [left_slot, right_slot],
        )),
        RunInstruction::ArithmeticSlots {
            arithmetic_operator,
            target_slot,
            left_slot,
            right_slot,
        } => Some((arithmetic_operator, target_slot, [left_slot, right_slot])),
        _ => None,
    }
}

/// Whether a step only ends the value of this slot.
fn ends_slot(run_instruction: &RunInstruction, ended_slot: u32) -> bool {
    matches!(
        run_instruction,
        RunInstruction::GeneralStep(CodeInstruction::UnsetSlot { variable_slot, .. })
            if *variable_slot == ended_slot
    )
}

/// Whether both temporary values end soon, with sums of others only before
/// that: nothing reads them.
fn ends_values(later_steps: &[RunInstruction], value_slots: [u32; 2]) -> bool {
    let mut ended_count = 0;
    for &later_step in later_steps {
        if let RunInstruction::GeneralStep(CodeInstruction::UnsetSlot { variable_slot, .. }) =
            later_step
        {
            ended_count += usize::from(value_slots.contains(&variable_slot));
        } else if !read_slot_sum(later_step).is_some_and(|(_, target_slot, operand_slots)| {
            !value_slots.contains(&target_slot)
                && !operand_slots
                    .iter()
                    .any(|operand_slot| value_slots.contains(operand_slot))
        }) {
            return false;
        }
        if ended_count == value_slots.len() {
            return true;
        }
    }
    false
}

/// The step after a [`RunInstruction::LinkByName`], which a link that
/// answers it goes past.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LinkCheck {
    OtherStep,
    /// The jump for a name that is no plain one.
    JumpIfOther,
}

/// Tells each step that links a name what is after it.
fn join_link_checks(run_instruction_items: &mut [RunInstruction], joined_range: &Range<usize>) {
    for link_index in joined_range.start..joined_range.end.saturating_sub(1) {
        let after_step = run_instruction_items[link_index + 1];
        let RunInstruction::LinkByName {
            checked_slot,
            next_check,
            ..
        } = &mut run_instruction_items[link_index]
        else {
            continue;
        };
        *next_check = match after_step {
            RunInstruction::JumpIfSlot {
                condition_slot,
                jump_when: false,
                ..
            } if condition_slot == *checked_slot => LinkCheck::JumpIfOther,
            _ => LinkCheck::OtherStep,
        };
    }
}

/// Joins `$shared <operator>= $right` of a variable used with `&` in one
/// [`RunInstruction::ChangeShared`]: where the end of the temporary value
/// comes right after, nothing else reads it. `$variable = ++$shared` too,
/// whose copy of the temporary value comes just before that end.
pub(super) fn join_shared_changes(
    run_instruction_items: &mut [RunInstruction],
    joined_range: &Range<usize>,
) {
    choose_shared_steps(run_instruction_items, joined_range);
    join_link_checks(run_instruction_items, joined_range);
    for read_index in joined_range.start..joined_range.end.saturating_sub(3) {
        let RunInstruction::GeneralStep(CodeInstruction::ReadShared {
            target_slot,
            variable_slot: shared_slot,
            frame_index,
            is_quiet: false,
            is_taken: false,
        }) = run_instruction_items[read_index]
        else {
            continue;
        };
        let (arithmetic_operator, changed_slots, right_slot, right_number) =
            match run_instruction_items[read_index + 1] {
                RunInstruction::AddSlots {
                    target_slot,
                    left_slot,
                    right_slot,
                } => (
                    ArithmeticOperator::AddOperator,
                    [target_slot, left_slot],
                    right_slot,
                    0,
                ),
                RunInstruction::ArithmeticSlots {
                    arithmetic_operator,
                    target_slot,
                    left_slot,
                    right_slot,
                } => (arithmetic_operator, [target_slot, left_slot], right_slot, 0),
                RunInstruction::ArithmeticConstant {
                    arithmetic_operator,
                    target_slot,
                    left_slot,
                    right_number,
                } => (
                    arithmetic_operator,
                    [target_slot, left_slot],
                    NO_RESULT_SLOT,
                    right_number,
                ),
                RunInstruction::AddConstant {
                    target_slot,
                    left_slot,
                    right_number,
                    is_turned: false,
                } => (
                    ArithmeticOperator::AddOperator,
                    [target_slot, left_slot],
                    NO_RESULT_SLOT,
                    right_number,
                ),
                RunInstruction::StepAlone {
                    step_direction,
                    variable_slot,
                } => (
                    match step_direction {
                        StepDirection::StepUp => ArithmeticOperator::AddOperator,
                        StepDirection::StepDown => ArithmeticOperator::SubtractOperator,
                    },
                    [variable_slot; 2],
                    NO_RESULT_SLOT,
                    1,
                ),
                _ => continue,
            };
        let (given_slot, end_index) = match run_instruction_items[read_index + 3] {
            RunInstruction::CopySlot {
                target_slot: given_slot,
                source_slot,
            } if source_slot == target_slot
                && ![target_slot, shared_slot].contains(&given_slot)
                && read_index + 4 < joined_range.end =>
            {
                (given_slot, read_index + 4)
            }
            _ => (NO_RESULT_SLOT, read_index + 3),
        };
        if changed_slots == [target_slot; 2]
            && right_slot != target_slot
            && matches!(
                arithmetic_operator,
                ArithmeticOperator::AddOperator
                    | ArithmeticOperator::SubtractOperator
                    | ArithmeticOperator::MultiplyOperator
            )
            && matches!(
                run_instruction_items[read_index + 2],
                RunInstruction::GeneralStep(CodeInstruction::WriteShared {
                    variable_slot,
                    source_operand: ValueOperand::SlotValue(source_slot),
                }) if variable_slot == shared_slot && source_slot == target_slot
            )
            && matches!(
                run_instruction_items[end_index],
                RunInstruction::GeneralStep(CodeInstruction::UnsetSlot { variable_slot, .. })
                    if variable_slot == target_slot
            )
        {
            run_instruction_items[read_index] = RunInstruction::ChangeShared {
                arithmetic_operator,
                shared_slot,
                right_slot,
                right_number,
                target_slot,
                frame_index,
                given_slot,
                after_index: end_index as u32 + 1,
            };
        }
    }
    join_named_changes(run_instruction_items, joined_range);
}

/// Joins the link of a variable by its name with the change made through
/// it, when the link ends right after ([`RunInstruction::ChangeNamed`]).
fn join_named_changes(run_instruction_items: &mut [RunInstruction], joined_range: &Range<usize>) {
    for link_index in joined_range.clone() {
        let joined_steps = &run_instruction_items[link_index..joined_range.end];
        if let Some(joined_step) = find_named_change(joined_steps, link_index as u32) {
            run_instruction_items[link_index] = joined_step;
        }
    }
}

/// The step for the link that `joined_steps` start with, whose index is
/// `link_index`.
fn find_named_change(joined_steps: &[RunInstruction], link_index: u32) -> Option<RunInstruction> {
    let RunInstruction::LinkByName {
        linked_slot,
        name_operand: ValueOperand::SlotValue(name_slot),
        frame_index,
        place_index,
        is_stored: false,
        checked_slot,
        own_frame,
        ..
    } = *joined_steps.first()?
    else {
        return None;
    };
    let mut step_index = 1;
    if checked_slot != NO_RESULT_SLOT {
        let RunInstruction::JumpIfSlot {
            condition_slot,
            jump_when: false,
            ..
        } = *joined_steps.get(step_index)?
        else {
            return None;
        };
        if condition_slot != checked_slot {
            return None;
        }
        step_index += 1;
    }
    // The other value may be copied first.
    let mut copied_value = None;
    if let RunInstruction::GeneralStep(CodeInstruction::ReadShared {
        target_slot,
        variable_slot,
        is_quiet: false,
        is_taken: false,
        ..
    }) = *joined_steps.get(step_index)?
    {
        copied_value = Some((target_slot, variable_slot));
        step_index += 1;
    }
    let RunInstruction::ChangeShared {
        arithmetic_operator,
        shared_slot,
        right_slot,
        right_number,
        given_slot: NO_RESULT_SLOT,
        after_index,
        ..
    } = *joined_steps.get(step_index)?
    else {
        return None;
    };
    let right_slot = match copied_value {
        Some((copy_slot, variable_slot)) if copy_slot == right_slot => variable_slot,
        Some(_) => return None,
        None => right_slot,
    };
    if shared_slot != linked_slot || [linked_slot, name_slot].contains(&right_slot) {
        return None;
    }
    // The link ends, and so does the copy.
    let mut ended_slots = vec![linked_slot];
    ended_slots.extend(copied_value.map(|(copy_slot, _)| copy_slot));
    let mut after_step = after_index.checked_sub(link_index)? as usize;
    while !ended_slots.is_empty() {
        let RunInstruction::GeneralStep(CodeInstruction::UnsetSlot { variable_slot, .. }) =
            *joined_steps.get(after_step)?
        else {
            return None;
        };
        let ended_count = ended_slots.len();
        ended_slots.retain(|&ended_slot| ended_slot != variable_slot);
        if ended_slots.len() == ended_count {
            return None;
        }
        after_step += 1;
    }
    let after_index = match joined_steps.get(after_step) {
        Some(&RunInstruction::JumpAlways { target_index }) if target_index > link_index => {
            target_index
        }
        _ => link_index + after_step as u32,
    };
    Some(RunInstruction::ChangeNamed {
        arithmetic_operator,
        linked_slot,
        name_slot,
        frame_index,
        place_index,
        checked_slot,
        own_frame,
        right_slot,
        after_index,
        right_number,
    })
}
