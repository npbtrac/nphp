//! What is known of a function's body once it is copied where it is called
//! (epic 19, story 5): a comparison of two values written in the script, as
//! `$given === null` is when the call gives `null`, has one answer, and a
//! closure just found to be of a function needs no second look. The steps
//! no path reaches then go. Code from `eval` in a compiled program goes
//! without this.

use crate::script_bytecode::{
    ClosureStep, CodeInstruction, CopiedStep, ValueOperand, change_jump_target, find_jump_target,
    find_written_slot, is_plain_step, list_operands,
};
use crate::script_program::ScriptConstant;
use crate::value_rules::ComparisonOperator;

/// The steps of a copied body, whose jumps count from its first one, less
/// those that do nothing or that nothing reaches.
pub(crate) fn settle_steps(
    step_items: Vec<CopiedStep>,
    constant_items: &[ScriptConstant],
) -> Vec<CopiedStep> {
    let mut settled_items: Vec<Option<CopiedStep>> = step_items
        .iter()
        .enumerate()
        .map(|(step_index, &(code_instruction, instruction_place))| {
            let Some((is_jumping, target_index)) = settle_jump(code_instruction, constant_items)
            else {
                return Some((code_instruction, instruction_place));
            };
            (is_jumping && target_index as usize != step_index + 1)
                .then_some((CodeInstruction::JumpTo { target_index }, instruction_place))
        })
        .collect();
    drop_known_looks(&mut settled_items);
    give_values_early(&mut settled_items);
    if settled_items
        .iter()
        .zip(&step_items)
        .all(|(settled_item, step_item)| settled_item.as_ref() == Some(step_item))
    {
        return step_items;
    }
    drop_unreached_steps(&mut settled_items);
    drop_short_jumps(&mut settled_items);
    let mut new_places = Vec::with_capacity(settled_items.len() + 1);
    let mut new_count = 0;
    for settled_item in &settled_items {
        new_places.push(new_count);
        new_count += u32::from(settled_item.is_some());
    }
    new_places.push(new_count);
    settled_items
        .into_iter()
        .flatten()
        .map(|(mut code_instruction, instruction_place)| {
            if let Some(target_index) = find_jump_target(code_instruction) {
                change_jump_target(&mut code_instruction, new_places[target_index as usize]);
            }
            (code_instruction, instruction_place)
        })
        .collect()
}

/// Whether a jump after `===` or `!==` of two values written in the script
/// is taken, and where to; `None` for any other step.
fn settle_jump(
    code_instruction: CodeInstruction,
    constant_items: &[ScriptConstant],
) -> Option<(bool, u32)> {
    let CodeInstruction::JumpIfCompare {
        comparison_operator,
        jump_when,
        left_operand,
        right_operand,
        target_index,
    } = code_instruction
    else {
        return None;
    };
    let is_same = compare_written(left_operand, right_operand, constant_items)?;
    let is_true = match comparison_operator {
        ComparisonOperator::IsIdentical => is_same,
        ComparisonOperator::NotIdentical => !is_same,
        _ => return None,
    };
    Some((is_true == jump_when, target_index))
}

/// Whether two values written in the script are identical; `None` when
/// one isn't, or is a float or an array.
fn compare_written(
    left_operand: ValueOperand,
    right_operand: ValueOperand,
    constant_items: &[ScriptConstant],
) -> Option<bool> {
    let read_written = |value_operand| match value_operand {
        ValueOperand::ConstantValue(whole_number) => {
            Some(ScriptConstant::IntegerNumber(whole_number))
        }
        ValueOperand::ConstantItem(constant_index) => {
            let constant_item = constant_items.get(constant_index as usize)?;
            match constant_item {
                ScriptConstant::NullValue
                | ScriptConstant::BooleanValue(_)
                | ScriptConstant::IntegerNumber(_)
                | ScriptConstant::TextBytes(_) => Some(constant_item.clone()),
                ScriptConstant::FloatNumber(_) | ScriptConstant::ArrayItems(_) => None,
            }
        }
        ValueOperand::SlotValue(_) => None,
    };
    Some(read_written(left_operand)? == read_written(right_operand)?)
}

/// Drops each look at a closure that comes after the same look, with
/// nothing between them but reads of what the closure holds: those run no
/// other code, so the slot has the same closure still.
fn drop_known_looks(settled_items: &mut [Option<CopiedStep>]) {
    let jump_targets: Vec<usize> = settled_items
        .iter()
        .flatten()
        .filter_map(|step_item| find_jump_target(step_item.0))
        .map(|target_index| target_index as usize)
        .collect();
    let mut known_look = None;
    for (step_index, settled_item) in settled_items.iter_mut().enumerate() {
        if jump_targets.contains(&step_index) {
            known_look = None;
        }
        match settled_item.map(|step_item| step_item.0) {
            Some(CodeInstruction::JumpUnlessClosure {
                checked_slot,
                function_index,
                is_named,
                ..
            }) => {
                let own_look = Some((checked_slot, function_index, is_named));
                if known_look == own_look {
                    *settled_item = None;
                }
                known_look = own_look;
            }
            Some(CodeInstruction::UseClosure {
                target_slot,
                closure_step: ClosureStep::CopyTaken { .. },
            }) if known_look.is_some_and(|(checked_slot, ..)| checked_slot != target_slot) => {}
            None => {}
            Some(_) => known_look = None,
        }
    }
}

/// Gives what a jump to a `return` gives where the jump is: the value is
/// then often written right there, and goes at once where the call's goes.
fn give_values_early(settled_items: &mut [Option<CopiedStep>]) {
    for step_index in 0..settled_items.len() {
        let Some((CodeInstruction::JumpTo { target_index }, _)) = settled_items[step_index] else {
            continue;
        };
        let target_step = settled_items
            .get(target_index as usize..)
            .and_then(|target_items| target_items.iter().flatten().next().copied());
        if let Some((CodeInstruction::ReturnValue { .. }, _)) = target_step {
            settled_items[step_index] = target_step;
        }
    }
}

/// Drops each jump to the step that comes next anyway.
fn drop_short_jumps(settled_items: &mut [Option<CopiedStep>]) {
    for step_index in 0..settled_items.len() {
        if let Some((CodeInstruction::JumpTo { target_index }, _)) = settled_items[step_index]
            && settled_items
                .get(step_index + 1..target_index as usize)
                .is_some_and(|passed_items| passed_items.iter().all(Option::is_none))
        {
            settled_items[step_index] = None;
        }
    }
}

/// Moves what a copied body with no jumps reads for the last time when it
/// keeps it in a closure, in place of a copy: a slot of `released_slots`
/// that only the steps at the body's end read, none of which can fail in a
/// way that shows the call's values. Such a slot holds nothing then.
pub(crate) fn move_kept_values(
    copied_items: &mut [CopiedStep],
    return_operand: ValueOperand,
    released_slots: &mut Vec<u32>,
) {
    let end_start = copied_items
        .iter()
        .rposition(|step_item| {
            !matches!(
                step_item.0,
                CodeInstruction::CopyValue { .. }
                    | CodeInstruction::UseClosure {
                        closure_step: ClosureStep::CreateClosure { .. }
                            | ClosureStep::CopyIfSet { .. },
                        ..
                    }
            )
        })
        .map_or(0, |last_other| last_other + 1);
    let makes_closure = copied_items[end_start..].iter().any(|step_item| {
        matches!(
            step_item.0,
            CodeInstruction::UseClosure {
                closure_step: ClosureStep::CreateClosure { .. },
                ..
            }
        )
    });
    if !makes_closure {
        return;
    }
    released_slots.retain(|&released_slot| {
        let mut reading_items = (end_start..copied_items.len()).filter(|&step_index| {
            list_operands(copied_items[step_index].0)
                .contains(&Some(ValueOperand::SlotValue(released_slot)))
        });
        let (Some(read_index), None) = (reading_items.next(), reading_items.next()) else {
            return true;
        };
        let (CodeInstruction::CopyValue { target_slot, .. }
        | CodeInstruction::UseClosure {
            target_slot,
            closure_step: ClosureStep::CopyIfSet { .. },
        }) = copied_items[read_index].0
        else {
            return true;
        };
        if return_operand == ValueOperand::SlotValue(released_slot) || target_slot == released_slot
        {
            return true;
        }
        copied_items[read_index].0 = CodeInstruction::MoveValue {
            target_slot,
            source_slot: released_slot,
        };
        false
    });
}

/// Whether a step may read or write a slot: not when each is of a kind
/// whose operands are all known, and has it in none.
pub(crate) fn may_use_slot(copied_items: &[CopiedStep], used_slot: u32) -> bool {
    copied_items.iter().any(|&(code_instruction, _)| {
        let is_known = is_plain_step(code_instruction)
            || matches!(
                code_instruction,
                CodeInstruction::ReturnValue { .. }
                    | CodeInstruction::JumpTo { .. }
                    | CodeInstruction::JumpIfCompare { .. }
                    | CodeInstruction::JumpIfLess { .. }
                    | CodeInstruction::JumpIfValue { .. }
            );
        !is_known
            || find_written_slot(code_instruction) == Some(used_slot)
            || list_operands(code_instruction).contains(&Some(ValueOperand::SlotValue(used_slot)))
    })
}

/// Drops the steps no path from the first one reaches.
fn drop_unreached_steps(settled_items: &mut [Option<CopiedStep>]) {
    let mut reached_items = vec![false; settled_items.len()];
    let mut waiting_items = vec![0];
    while let Some(first_index) = waiting_items.pop() {
        for step_index in first_index..settled_items.len() {
            if std::mem::replace(&mut reached_items[step_index], true) {
                break;
            }
            let Some((code_instruction, _)) = settled_items[step_index] else {
                continue;
            };
            if let Some(target_index) = find_jump_target(code_instruction) {
                waiting_items.push(target_index as usize);
            }
            if let CodeInstruction::JumpTo { .. } | CodeInstruction::ReturnValue { .. } =
                code_instruction
            {
                break;
            }
        }
    }
    for (settled_item, is_reached) in settled_items.iter_mut().zip(reached_items) {
        if !is_reached {
            *settled_item = None;
        }
    }
}

#[cfg(test)]
mod settled_paths_test {
    use super::*;
    use crate::script_bytecode::InstructionPlace;

    fn place_steps(instruction_items: &[CodeInstruction]) -> Vec<CopiedStep> {
        instruction_items
            .iter()
            .map(|&code_instruction| (code_instruction, InstructionPlace::default()))
            .collect()
    }

    fn look_step(checked_slot: u32, target_index: u32) -> CodeInstruction {
        CodeInstruction::JumpUnlessClosure {
            checked_slot,
            function_index: 1,
            is_named: false,
            target_index,
        }
    }

    fn return_step(slot_index: u32) -> CodeInstruction {
        CodeInstruction::ReturnValue {
            return_operand: ValueOperand::SlotValue(slot_index),
        }
    }

    fn compare_step(
        comparison_operator: ComparisonOperator,
        right_operand: ValueOperand,
    ) -> CodeInstruction {
        CodeInstruction::JumpIfCompare {
            comparison_operator,
            jump_when: false,
            left_operand: ValueOperand::ConstantItem(0),
            right_operand,
            target_index: 2,
        }
    }

    #[test]
    fn settle_written_comparisons() {
        let constant_items = [ScriptConstant::NullValue, ScriptConstant::FloatNumber(1.0)];
        let null_operand = ValueOperand::ConstantItem(0);
        for (compared_step, kept_slot) in [
            (
                compare_step(ComparisonOperator::IsIdentical, null_operand),
                5,
            ),
            (
                compare_step(ComparisonOperator::NotIdentical, null_operand),
                6,
            ),
            (
                compare_step(
                    ComparisonOperator::IsIdentical,
                    ValueOperand::ConstantValue(0),
                ),
                6,
            ),
        ] {
            let settled_items = settle_steps(
                place_steps(&[compared_step, return_step(5), return_step(6)]),
                &constant_items,
            );
            let left_steps: Vec<CodeInstruction> = settled_items
                .iter()
                .map(|step_item| step_item.0)
                .filter(|code_instruction| {
                    !matches!(code_instruction, CodeInstruction::JumpTo { .. })
                })
                .collect();
            assert_eq!(left_steps, [return_step(kept_slot)]);
        }
        // A float is compared when the script runs.
        let step_items = place_steps(&[
            compare_step(
                ComparisonOperator::IsIdentical,
                ValueOperand::ConstantItem(1),
            ),
            return_step(5),
            return_step(6),
        ]);
        assert_eq!(
            settle_steps(step_items.clone(), &constant_items),
            step_items
        );
    }

    #[test]
    fn look_once_at_a_closure() {
        let settled_items = settle_steps(
            place_steps(&[
                look_step(3, 4),
                look_step(3, 3),
                return_step(5),
                return_step(6),
                return_step(7),
            ]),
            &[],
        );
        assert_eq!(
            settled_items,
            place_steps(&[look_step(3, 2), return_step(5), return_step(7)])
        );
    }

    #[test]
    fn look_again_after_other_steps() {
        let step_items = place_steps(&[
            look_step(3, 4),
            CodeInstruction::CopyValue {
                target_slot: 3,
                source_operand: ValueOperand::SlotValue(4),
            },
            look_step(3, 4),
            return_step(5),
            return_step(6),
        ]);
        assert_eq!(settle_steps(step_items.clone(), &[]), step_items);
        let other_slot = place_steps(&[
            look_step(3, 3),
            look_step(4, 3),
            return_step(5),
            return_step(6),
        ]);
        assert_eq!(settle_steps(other_slot.clone(), &[]), other_slot);
    }
}
