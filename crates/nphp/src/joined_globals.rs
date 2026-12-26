//! The steps of a copied body on variables of the script's own scope,
//! where the copy runs in that scope (epic 19, story 4): `$GLOBALS['name']`
//! and the variables of `global` and `static` are slots of its own frame
//! there. A body reads one into a temporary value, works on that and
//! writes it back; here the steps work on the variable itself, as those
//! of the script do.

use alloc::vec::Vec;

use crate::script_bytecode::{
    CodeInstruction, InstructionPlace, NO_RESULT_SLOT, StoredOperand, ValueOperand,
    change_read_slot, change_target, find_jump_target, find_written_slot, is_plain_step,
    list_read_slots,
};

/// An instruction of a copied body with its place.
type CopiedStep = (CodeInstruction, InstructionPlace);

/// What the steps of a body that aren't in the list read, or end.
pub(crate) struct OutsideUse<'body> {
    /// The value the body gives, when a step past the list reads it.
    pub(crate) return_operand: Option<ValueOperand>,
    /// All the body's steps, when the list is a part of them.
    pub(crate) other_items: &'body [CopiedStep],
}

impl OutsideUse<'_> {
    /// Whether a step outside `own_range` may read the slot.
    fn may_read(&self, read_slot: u32, own_range: &core::ops::Range<usize>) -> bool {
        self.return_operand == Some(ValueOperand::SlotValue(read_slot))
            || self
                .other_items
                .iter()
                .enumerate()
                .any(|(step_index, &(code_instruction, _))| {
                    !own_range.contains(&step_index) && may_use(code_instruction, read_slot)
                })
    }
}

/// Whether a step may read a slot: any does that isn't known not to.
fn may_use(code_instruction: CodeInstruction, read_slot: u32) -> bool {
    match code_instruction {
        CodeInstruction::UnsetSlot { .. }
        | CodeInstruction::JumpTo { .. }
        | CodeInstruction::PrintText { .. }
        | CodeInstruction::FillGlobal { .. }
        | CodeInstruction::ReadGlobal { .. } => false,
        CodeInstruction::StepSlot { variable_slot, .. } => variable_slot == read_slot,
        CodeInstruction::JumpIfPresent { checked_slot, .. } => checked_slot == read_slot,
        CodeInstruction::JumpIfValue {
            condition_operand, ..
        } => condition_operand == ValueOperand::SlotValue(read_slot),
        CodeInstruction::JumpIfLess {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JumpIfCompare {
            left_operand,
            right_operand,
            ..
        } => [left_operand, right_operand].contains(&ValueOperand::SlotValue(read_slot)),
        CodeInstruction::WriteOffset { .. } => {
            list_read_slots(code_instruction).contains(&Some(read_slot))
        }
        _ if is_plain_step(code_instruction)
            || matches!(
                code_instruction,
                CodeInstruction::CheckType { .. }
                    | CodeInstruction::WriteGlobal { .. }
                    | CodeInstruction::ReturnValue { .. }
                    | CodeInstruction::EchoValue { .. }
                    | CodeInstruction::JoinParts { .. }
            ) =>
        {
            list_read_slots(code_instruction).contains(&Some(read_slot))
        }
        _ => true,
    }
}

/// The step with `new_slot` read where it read `old_slot`; `None` for one
/// that has to stay as it is.
fn change_any_read(
    code_instruction: CodeInstruction,
    old_slot: u32,
    new_slot: u32,
) -> Option<CodeInstruction> {
    if is_plain_step(code_instruction) {
        return Some(change_read_slot(code_instruction, old_slot, new_slot));
    }
    let old_operand = ValueOperand::SlotValue(old_slot);
    let new_operand = ValueOperand::SlotValue(new_slot);
    let mut changed_instruction = code_instruction;
    match &mut changed_instruction {
        CodeInstruction::EchoValue {
            echo_operand: read_operand,
        }
        | CodeInstruction::ReturnValue {
            return_operand: read_operand,
        }
        | CodeInstruction::WriteGlobal {
            source_operand: read_operand,
            ..
        }
        | CodeInstruction::CheckType {
            source_operand: read_operand,
            is_moved: false,
            ..
        }
        | CodeInstruction::JumpIfValue {
            condition_operand: read_operand,
            ..
        } if *read_operand == old_operand => *read_operand = new_operand,
        CodeInstruction::JumpIfPresent { checked_slot, .. } if *checked_slot == old_slot => {
            *checked_slot = new_slot;
        }
        CodeInstruction::JumpIfLess {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JumpIfCompare {
            left_operand,
            right_operand,
            ..
        } => {
            for read_operand in [left_operand, right_operand] {
                if *read_operand == old_operand {
                    *read_operand = new_operand;
                }
            }
        }
        CodeInstruction::WriteOffset {
            result_slot,
            container_slot,
            key_operand,
            stored_operand,
            is_moved,
        } if *container_slot != old_slot
            && *container_slot != new_slot
            && ![old_slot, new_slot].contains(result_slot)
            && (!*is_moved || *stored_operand != StoredOperand::SlotValue(old_slot)) =>
        {
            if *key_operand == old_operand {
                *key_operand = new_operand;
            }
            if *stored_operand == StoredOperand::SlotValue(old_slot) {
                *stored_operand = StoredOperand::SlotValue(new_slot);
            }
        }
        _ => return None,
    }
    Some(changed_instruction)
}

/// Whether a step leaves the variable `global_slot` as it is, for sure.
fn keeps_global(code_instruction: CodeInstruction, global_slot: u32) -> bool {
    match code_instruction {
        CodeInstruction::WriteGlobal {
            global_slot: written_slot,
            ..
        }
        | CodeInstruction::FillGlobal {
            global_slot: written_slot,
        } => written_slot != global_slot,
        CodeInstruction::ReadGlobal {
            global_slot: read_slot,
            is_taken,
            ..
        } => !is_taken || read_slot != global_slot,
        CodeInstruction::WriteOffset {
            result_slot,
            container_slot,
            ..
        } => result_slot != global_slot && container_slot != global_slot,
        CodeInstruction::UnsetSlot { variable_slot, .. }
        | CodeInstruction::StepSlot { variable_slot, .. } => variable_slot != global_slot,
        CodeInstruction::PrintText { .. }
        | CodeInstruction::EchoValue { .. }
        | CodeInstruction::JumpTo { .. }
        | CodeInstruction::JumpIfPresent { .. }
        | CodeInstruction::JumpIfLess { .. }
        | CodeInstruction::JumpIfCompare { .. }
        | CodeInstruction::JumpIfValue { .. } => true,
        CodeInstruction::CheckType { target_slot, .. } => target_slot != global_slot,
        _ => {
            is_plain_step(code_instruction)
                && find_written_slot(code_instruction) != Some(global_slot)
        }
    }
}

/// The step that changes `old_slot` where it is (`$name++`,
/// `$name += <value>`, `$name .= <value>`), on `new_slot` instead.
fn change_own_step(
    code_instruction: CodeInstruction,
    old_slot: u32,
    new_slot: u32,
) -> Option<CodeInstruction> {
    match code_instruction {
        CodeInstruction::StepSlot {
            variable_slot,
            step_direction,
        } if variable_slot == old_slot => Some(CodeInstruction::StepSlot {
            variable_slot: new_slot,
            step_direction,
        }),
        CodeInstruction::ArithmeticValue {
            target_slot,
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JoinValues {
            target_slot,
            left_operand,
            right_operand,
        } if target_slot == old_slot
            && left_operand == ValueOperand::SlotValue(old_slot)
            && right_operand != left_operand =>
        {
            change_target(
                change_read_slot(code_instruction, old_slot, new_slot),
                new_slot,
            )
        }
        _ => None,
    }
}

/// The steps of `step_items` in `own_range`, which run one after the
/// other, on the variables themselves; `None` for one that isn't needed.
/// `temporary_start` is the first of the body's temporary values,
/// `variable_start` the first of its variables that aren't parameters;
/// `is_surely_set` says which variables have a value before the first.
/// `followed_slots` gets the slots nothing has a value in any more, each
/// with the variable it was read from.
pub(crate) fn join_steps(
    step_items: &[CopiedStep],
    own_range: core::ops::Range<usize>,
    (temporary_start, variable_start): (u32, u32),
    outside_use: &OutsideUse<'_>,
    is_surely_set: impl Fn(u32) -> bool,
    followed_slots: &mut Vec<(u32, u32)>,
) -> Vec<Option<CopiedStep>> {
    let mut joined_items: Vec<Option<CopiedStep>> = step_items[own_range.clone()]
        .iter()
        .copied()
        .map(Some)
        .collect();
    let is_unread = |read_slot: u32| !outside_use.may_read(read_slot, &own_range);
    let mut set_slots: Vec<u32> = Vec::new();
    // The variables whose value a step takes out and gives back.
    let mut taken_slots: Vec<u32> = Vec::new();
    // The variables read into slots as they are.
    let mut read_slots: Vec<u32> = Vec::new();
    // A variable of the body has one value: no other step writes it but
    // those that change it where it is.
    let is_own_slot = |read_slot: u32| {
        read_slot >= temporary_start
            || read_slot >= variable_start
                && step_items
                    .iter()
                    .filter(|&&(code_instruction, _)| {
                        list_written_slots(code_instruction).contains(&Some(read_slot))
                            && change_own_step(code_instruction, read_slot, read_slot).is_none()
                    })
                    .count()
                    == 1
    };
    for step_index in 0..joined_items.len() {
        let Some((code_instruction, instruction_place)) = joined_items[step_index] else {
            continue;
        };
        match code_instruction {
            CodeInstruction::FillGlobal { global_slot } => {
                if is_surely_set(global_slot) || set_slots.contains(&global_slot) {
                    joined_items[step_index] = None;
                } else {
                    set_slots.push(global_slot);
                }
            }
            CodeInstruction::ReadGlobal {
                target_slot: read_slot,
                global_slot,
                is_taken: false,
                ..
            }
            | CodeInstruction::CopyValue {
                target_slot: read_slot,
                source_operand: ValueOperand::SlotValue(global_slot),
            } if match code_instruction {
                CodeInstruction::ReadGlobal { .. } => {
                    is_surely_set(global_slot) || set_slots.contains(&global_slot)
                }
                _ => read_slots.contains(&global_slot),
            } && read_slot >= variable_start =>
            {
                if !read_slots.contains(&global_slot) {
                    read_slots.push(global_slot);
                }
                let changed_items = is_own_slot(read_slot)
                    .then(|| {
                        follow_read(
                            &joined_items[step_index + 1..],
                            (read_slot, global_slot),
                            (is_unread(read_slot), read_slot >= temporary_start),
                        )
                    })
                    .flatten();
                if let Some(changed_items) = changed_items {
                    joined_items[step_index] = None;
                    joined_items.splice(step_index + 1.., changed_items);
                    followed_slots.push((read_slot, global_slot));
                } else {
                    joined_items[step_index] = Some((
                        CodeInstruction::CopyValue {
                            target_slot: read_slot,
                            source_operand: ValueOperand::SlotValue(global_slot),
                        },
                        instruction_place,
                    ));
                }
            }
            CodeInstruction::ReadGlobal {
                global_slot,
                is_taken: true,
                ..
            } => taken_slots.push(global_slot),
            CodeInstruction::WriteGlobal {
                global_slot,
                source_operand,
            } if !taken_slots.contains(&global_slot) => {
                set_slots.push(global_slot);
                joined_items[step_index] = Some((
                    CodeInstruction::CopyValue {
                        target_slot: global_slot,
                        source_operand,
                    },
                    instruction_place,
                ));
                // A value worked out for the variable alone goes there.
                let before_index = joined_items[..step_index].iter().rposition(Option::is_some);
                if let ValueOperand::SlotValue(source_slot) = source_operand
                    && source_slot >= temporary_start
                    && let Some(before_index) = before_index
                    && let Some((before_step, before_place)) = joined_items[before_index]
                    && is_plain_step(before_step)
                    && find_written_slot(before_step) == Some(source_slot)
                    && !list_read_slots(before_step).contains(&Some(source_slot))
                    && is_unread(source_slot)
                    && !joined_items[step_index + 1..]
                        .iter()
                        .flatten()
                        .any(|&(later_step, _)| may_use(later_step, source_slot))
                    && let Some(retargeted_step) = change_target(before_step, global_slot)
                {
                    joined_items[before_index] = Some((retargeted_step, before_place));
                    joined_items[step_index] = None;
                }
            }
            _ => {}
        }
    }
    joined_items
}

/// The steps after a variable was read into `read_slot`, on the variable
/// itself; `None` when one of them needs the value apart.
/// `ends_unread`: nothing past them reads the slot; `is_temporary`: it is
/// no variable of the body.
fn follow_read(
    later_items: &[Option<CopiedStep>],
    (read_slot, global_slot): (u32, u32),
    (ends_unread, is_temporary): (bool, bool),
) -> Option<Vec<Option<CopiedStep>>> {
    let mut changed_items = later_items.to_vec();
    // Whether the value has changed and isn't written back yet.
    let mut is_waiting = false;
    let mut is_global_changed = false;
    let is_written_back = |step_index: usize| {
        later_items[step_index + 1..]
            .iter()
            .flatten()
            .next()
            .is_some_and(|later_step| {
                later_step.0
                    == CodeInstruction::WriteGlobal {
                        global_slot,
                        source_operand: ValueOperand::SlotValue(read_slot),
                    }
            })
    };
    for step_index in 0..changed_items.len() {
        let Some((code_instruction, instruction_place)) = changed_items[step_index] else {
            continue;
        };
        let changed_item = &mut changed_items[step_index];
        if matches!(code_instruction, CodeInstruction::UnsetSlot { variable_slot, .. }
            if variable_slot == read_slot)
        {
            *changed_item = None;
            return Some(changed_items);
        }
        if is_waiting {
            *changed_item = None;
            is_waiting = false;
            continue;
        }
        if find_written_slot(code_instruction) == Some(read_slot) {
            if is_global_changed {
                return None;
            }
            if is_written_back(step_index) {
                let own_step = change_own_step(code_instruction, read_slot, global_slot)?;
                *changed_item = Some((own_step, instruction_place));
                is_waiting = true;
                continue;
            }
            // From here on the slot has a value of its own.
            if !is_temporary {
                return None;
            }
            let changed_step = change_any_read(code_instruction, read_slot, global_slot)?;
            *changed_item = Some((changed_step, instruction_place));
            return Some(changed_items);
        }
        if may_use(code_instruction, read_slot) {
            if is_global_changed {
                return None;
            }
            let changed_step = change_any_read(code_instruction, read_slot, global_slot)?;
            *changed_item = Some((changed_step, instruction_place));
        }
        if !keeps_global(code_instruction, global_slot) {
            is_global_changed = true;
        }
    }
    ends_unread.then_some(changed_items)
}

/// Drops the ends of temporary values that no step writes any more.
pub(crate) fn drop_unused_ends(
    joined_items: &mut [Option<CopiedStep>],
    temporary_start: u32,
    return_operand: Option<ValueOperand>,
    released_slots: &mut Vec<u32>,
) {
    // What an element was given, which nothing reads.
    for step_index in 0..joined_items.len() {
        if let Some((CodeInstruction::WriteOffset { result_slot, .. }, _)) =
            joined_items[step_index]
            && result_slot != NO_RESULT_SLOT
            && result_slot >= temporary_start
            && return_operand != Some(ValueOperand::SlotValue(result_slot))
            && !joined_items
                .iter()
                .flatten()
                .any(|&(other_step, _)| may_use(other_step, result_slot))
            && let Some((CodeInstruction::WriteOffset { result_slot, .. }, _)) =
                &mut joined_items[step_index]
        {
            *result_slot = NO_RESULT_SLOT;
        }
    }
    let written_slots: Vec<u32> = joined_items
        .iter()
        .flatten()
        .flat_map(|&(code_instruction, _)| list_written_slots(code_instruction))
        .flatten()
        .collect();
    let is_unused =
        |ended_slot: u32| ended_slot >= temporary_start && !written_slots.contains(&ended_slot);
    for joined_item in joined_items.iter_mut() {
        if let Some((CodeInstruction::UnsetSlot { variable_slot, .. }, _)) = *joined_item
            && is_unused(variable_slot)
        {
            *joined_item = None;
        }
    }
    released_slots.retain(|&released_slot| !is_unused(released_slot));
}

/// The slots a step of a copied body may give a value.
fn list_written_slots(code_instruction: CodeInstruction) -> [Option<u32>; 3] {
    let (step_slot, result_slot) = match code_instruction {
        CodeInstruction::StepInto { variable_slot, .. } => (Some(variable_slot), None),
        CodeInstruction::WriteOffset {
            result_slot,
            container_slot,
            ..
        }
        | CodeInstruction::ChangePath {
            result_slot,
            container_slot,
            ..
        } => (Some(container_slot), Some(result_slot)),
        CodeInstruction::MoveValue { target_slot, .. }
        | CodeInstruction::ReadGlobal { target_slot, .. }
        | CodeInstruction::ReadByName { target_slot, .. }
        | CodeInstruction::ReadArgument { target_slot, .. }
        | CodeInstruction::ListArguments { target_slot, .. }
        | CodeInstruction::UsePointer { target_slot, .. } => (Some(target_slot), None),
        _ => (None, None),
    };
    [find_written_slot(code_instruction), step_slot, result_slot]
}

/// The steps of a body with more than one way through, joined between
/// the places its jumps lead to, with its jumps led to the steps' new
/// places.
pub(crate) fn join_paths(
    step_items: &[CopiedStep],
    (temporary_start, variable_start): (u32, u32),
    released_slots: &mut Vec<u32>,
    is_surely_set: impl Fn(u32) -> bool,
    followed_slots: &mut Vec<(u32, u32)>,
) -> Vec<CopiedStep> {
    let outside_use = OutsideUse {
        return_operand: None,
        other_items: step_items,
    };
    let mut start_places = vec![0, step_items.len()];
    for (step_index, &(code_instruction, _)) in step_items.iter().enumerate() {
        if let Some(target_index) = find_jump_target(code_instruction) {
            start_places.push(target_index as usize);
            start_places.push(step_index + 1);
        }
        if let CodeInstruction::ReturnValue { .. } = code_instruction {
            start_places.push(step_index + 1);
        }
    }
    start_places.sort_unstable();
    start_places.dedup();
    let mut joined_items = Vec::with_capacity(step_items.len());
    for part_range in start_places.windows(2) {
        joined_items.extend(join_steps(
            step_items,
            part_range[0]..part_range[1],
            (temporary_start, variable_start),
            &outside_use,
            &is_surely_set,
            followed_slots,
        ));
    }
    drop_unused_ends(&mut joined_items, temporary_start, None, released_slots);
    let mut new_places = Vec::with_capacity(joined_items.len() + 1);
    let mut new_count = 0;
    for joined_item in &joined_items {
        new_places.push(new_count);
        new_count += u32::from(joined_item.is_some());
    }
    new_places.push(new_count);
    joined_items
        .into_iter()
        .flatten()
        .map(|(mut code_instruction, instruction_place)| {
            if let Some(target_index) = find_jump_target(code_instruction) {
                crate::script_bytecode::change_jump_target(
                    &mut code_instruction,
                    new_places[target_index as usize],
                );
            }
            (code_instruction, instruction_place)
        })
        .collect()
}

#[cfg(test)]
mod joined_globals_test {
    use super::*;
    use crate::value_rules::ArithmeticOperator;

    const GLOBAL_SLOT: u32 = 1;
    const READ_SLOT: u32 = 9;

    fn read_step() -> CodeInstruction {
        CodeInstruction::ReadGlobal {
            target_slot: READ_SLOT,
            global_slot: GLOBAL_SLOT,
            is_quiet: true,
            is_taken: false,
        }
    }

    fn add_step(changed_slot: u32) -> CodeInstruction {
        CodeInstruction::ArithmeticValue {
            arithmetic_operator: ArithmeticOperator::AddOperator,
            target_slot: changed_slot,
            left_operand: ValueOperand::SlotValue(changed_slot),
            right_operand: ValueOperand::SlotValue(0),
        }
    }

    fn write_step() -> CodeInstruction {
        CodeInstruction::WriteGlobal {
            global_slot: GLOBAL_SLOT,
            source_operand: ValueOperand::SlotValue(READ_SLOT),
        }
    }

    fn echo_step(echoed_slot: u32) -> CodeInstruction {
        CodeInstruction::EchoValue {
            echo_operand: ValueOperand::SlotValue(echoed_slot),
        }
    }

    /// The steps joined, and the slots followed.
    fn join_all(
        code_items: &[CodeInstruction],
        return_operand: Option<ValueOperand>,
    ) -> (Vec<CodeInstruction>, Vec<(u32, u32)>) {
        let step_items: Vec<CopiedStep> = code_items
            .iter()
            .map(|&code_instruction| (code_instruction, InstructionPlace::default()))
            .collect();
        let mut followed_slots = Vec::new();
        let joined_items = join_steps(
            &step_items,
            0..step_items.len(),
            (8, 8),
            &OutsideUse {
                return_operand,
                other_items: &[],
            },
            |_| true,
            &mut followed_slots,
        );
        (
            joined_items
                .into_iter()
                .flatten()
                .map(|joined_step| joined_step.0)
                .collect(),
            followed_slots,
        )
    }

    /// `global $total; $total += $size;` is one step on the variable.
    #[test]
    fn change_variable_itself() {
        assert_eq!(
            join_all(
                &[
                    CodeInstruction::FillGlobal {
                        global_slot: GLOBAL_SLOT
                    },
                    read_step(),
                    add_step(READ_SLOT),
                    write_step(),
                ],
                None
            ),
            (vec![add_step(GLOBAL_SLOT)], vec![(READ_SLOT, GLOBAL_SLOT)])
        );
    }

    /// The value before the variable changed is read after: it stays apart.
    #[test]
    fn keep_value_before() {
        let (joined_items, followed_slots) = join_all(
            &[read_step(), add_step(GLOBAL_SLOT), echo_step(READ_SLOT)],
            None,
        );
        assert_eq!(
            joined_items,
            [
                CodeInstruction::CopyValue {
                    target_slot: READ_SLOT,
                    source_operand: ValueOperand::SlotValue(GLOBAL_SLOT),
                },
                add_step(GLOBAL_SLOT),
                echo_step(READ_SLOT),
            ]
        );
        assert!(followed_slots.is_empty());
    }
}
