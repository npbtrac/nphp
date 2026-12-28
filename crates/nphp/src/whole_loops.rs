//! Which variables of a loop hold whole numbers, for the second copy of a
//! loop that compiled programs run ([`crate::native_compiler`]).
//!
//! The ordinary code of a loop checks the types of both values before each
//! `+`, and writes the type of what it gives. In a loop that counts and
//! adds, they are the same in every turn. So a loop's code is written a
//! second time, for the case where they are whole numbers: the jump back
//! to the loop's head looks once at the types of the variables that
//! [`WholeLoop::find_head_slots`] names, and goes to the second copy when
//! all are whole numbers. There, only what can change a type is checked:
//! a sum that no longer fits 64 bits jumps to the same instruction of the
//! ordinary code. The values are in the same places in both copies, so
//! each can go on where the other stopped.

use crate::script_bytecode::{
    BytecodeProgram, ClosureStep, CodeInstruction, NO_RESULT_SLOT, ValueOperand, find_jump_target,
};
use crate::value_rules::{ArithmeticOperator, CastKind, ScopeUse};

/// The longest loop that gets a second copy, in instructions.
const MAX_LOOP_LENGTH: usize = 2048;
/// The most loops of one block that get one.
const MAX_LOOP_COUNT: usize = 256;
/// The most words of slot sets a loop's analysis holds (1 MiB).
const MAX_SET_WORDS: usize = 128 * 1024;
/// How often the analysis goes over a loop before it gives up: each time
/// after the first is for a loop inside another.
const MAX_PASS_COUNT: usize = 64;
/// How deep the files a loop includes are followed.
const MAX_FILE_DEPTH: usize = 16;

/// A set of slots, a bit each.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SlotSet {
    word_items: Vec<u64>,
}

impl SlotSet {
    fn create_empty(slot_count: usize) -> SlotSet {
        SlotSet {
            word_items: vec![0; slot_count.div_ceil(64)],
        }
    }

    pub fn has_slot(&self, slot_index: u32) -> bool {
        self.word_items
            .get(slot_index as usize / 64)
            .is_some_and(|set_word| set_word & (1 << (slot_index % 64)) != 0)
    }

    /// Whether the operand is a whole number: one written in the script,
    /// or a slot of this set.
    pub fn has_operand(&self, value_operand: ValueOperand) -> bool {
        match value_operand {
            ValueOperand::ConstantValue(_) => true,
            ValueOperand::ConstantItem(_) => false,
            ValueOperand::SlotValue(slot_index) => self.has_slot(slot_index),
        }
    }

    fn add_slot(&mut self, slot_index: u32) {
        if let Some(set_word) = self.word_items.get_mut(slot_index as usize / 64) {
            *set_word |= 1 << (slot_index % 64);
        }
    }

    fn remove_slot(&mut self, slot_index: u32) {
        if let Some(set_word) = self.word_items.get_mut(slot_index as usize / 64) {
            *set_word &= !(1 << (slot_index % 64));
        }
    }

    /// Keeps the slots that are in both; whether one went.
    fn keep_common(&mut self, other_set: &SlotSet) -> bool {
        let mut is_changed = false;
        for (set_word, other_word) in self.word_items.iter_mut().zip(&other_set.word_items) {
            let common_word = *set_word & other_word;
            is_changed |= common_word != *set_word;
            *set_word = common_word;
        }
        is_changed
    }

    fn list_slots(&self) -> impl Iterator<Item = u32> {
        self.word_items
            .iter()
            .enumerate()
            .flat_map(|(word_index, &set_word)| {
                (0..64)
                    .filter(move |bit_index| set_word & (1 << bit_index) != 0)
                    .map(move |bit_index| word_index as u32 * 64 + bit_index)
            })
    }
}

/// What an instruction writes.
#[derive(Debug, Clone, PartialEq)]
enum SlotEffect {
    /// These slots (no more than these); nothing else of the frame.
    WrittenSlots(Vec<u32>),
    /// Any slot: it finds variables by name, or runs code that does.
    AnySlot,
}

/// The slots `code_instruction` writes, in the frame it runs in.
fn find_slot_effect(
    bytecode_program: &BytecodeProgram,
    code_instruction: CodeInstruction,
    file_depth: usize,
) -> SlotEffect {
    SlotEffect::WrittenSlots(match code_instruction {
        // A variable whose reference nothing else has gets its value.
        CodeInstruction::JumpIfShared {
            first_slot,
            slot_bits,
            ..
        } => crate::script_bytecode::list_marked_slots(first_slot, slot_bits).collect(),
        CodeInstruction::PrintText { .. }
        | CodeInstruction::EchoValue { .. }
        | CodeInstruction::GiveNotice { .. }
        | CodeInstruction::JumpTo { .. }
        | CodeInstruction::JumpIfCompare { .. }
        | CodeInstruction::JumpIfValue { .. }
        | CodeInstruction::JumpIfPresent { .. }
        | CodeInstruction::JumpUnlessDeclared { .. }
        | CodeInstruction::JumpUnlessArray { .. }
        | CodeInstruction::JumpUnlessClosure { .. }
        | CodeInstruction::CheckDeclared { .. }
        | CodeInstruction::JumpIfLess { .. }
        | CodeInstruction::StartCall { .. }
        | CodeInstruction::PassArgument { .. }
        | CodeInstruction::PathKey { .. }
        | CodeInstruction::ReturnValue { .. }
        | CodeInstruction::ReturnFromFile { .. }
        | CodeInstruction::StopUnmatched { .. }
        | CodeInstruction::RefuseReference { .. }
        | CodeInstruction::RefuseArgument { .. }
        | CodeInstruction::RefuseUnbuilt { .. }
        | CodeInstruction::WriteGlobal { .. }
        | CodeInstruction::UnsetGlobal { .. }
        | CodeInstruction::SilenceEnd { .. }
        | CodeInstruction::CheckName { .. }
        | CodeInstruction::StopName { .. }
        | CodeInstruction::StopMissing { .. }
        | CodeInstruction::StopReturn { .. }
        | CodeInstruction::CheckGiven { .. }
        | CodeInstruction::EnterBody { .. }
        // It writes only a cell of the place's own.
        | CodeInstruction::KeepDefault { .. } => Vec::new(),
        CodeInstruction::WriteShared { variable_slot, .. } => vec![variable_slot],
        // In the script's own frame it is a slot of this one.
        CodeInstruction::FillGlobal { global_slot } => vec![global_slot],
        CodeInstruction::ShareGlobal { target_slot, .. } => vec![target_slot],
        CodeInstruction::BindResult {
            target_slot,
            source_slot,
            ..
        } => vec![target_slot, source_slot],
        CodeInstruction::ShareSpread {
            array_slot,
            source_slot,
            ..
        } => vec![array_slot, source_slot],
        // Both hold the reference after it.
        CodeInstruction::ShareSlot {
            target_slot,
            source_slot,
        } => vec![target_slot, source_slot],
        CodeInstruction::UseScope {
            target_slot,
            scope_use: ScopeUse::CollectNames | ScopeUse::ListVariables,
            ..
        } => vec![target_slot],
        CodeInstruction::UseClosure {
            target_slot,
            closure_step,
        } => match closure_step {
            ClosureStep::CreateClosure {
                first_slot,
                value_count,
                ..
            } => core::iter::once(target_slot)
                .chain(first_slot..first_slot + value_count)
                .collect(),
            _ => vec![target_slot],
        },
        CodeInstruction::CopyValue { target_slot, .. }
        | CodeInstruction::CheckType { target_slot, .. }
        | CodeInstruction::ArithmeticValue { target_slot, .. }
        | CodeInstruction::ReadOffset { target_slot, .. }
        | CodeInstruction::ReadPath { target_slot, .. }
        | CodeInstruction::CountItems { target_slot, .. }
        | CodeInstruction::StartArray { target_slot, .. }
        | CodeInstruction::AddElement { target_slot, .. }
        | CodeInstruction::SpreadArray { target_slot, .. }
        | CodeInstruction::SetPlace { target_slot, .. }
        | CodeInstruction::MoveValue { target_slot, .. }
        | CodeInstruction::JoinParts { target_slot, .. }
        | CodeInstruction::JoinValues { target_slot, .. }
        | CodeInstruction::CompareValues { target_slot, .. }
        | CodeInstruction::NotValue { target_slot, .. }
        | CodeInstruction::CastValue { target_slot, .. }
        | CodeInstruction::RandomInto { target_slot, .. }
        | CodeInstruction::FinishCall { target_slot, .. }
        | CodeInstruction::ReadConstant { target_slot, .. }
        | CodeInstruction::LoadPlacePath { target_slot, .. }
        | CodeInstruction::ReadByName { target_slot, .. }
        | CodeInstruction::ReadGlobal { target_slot, .. }
        | CodeInstruction::ReadShared { target_slot, .. }
        | CodeInstruction::ListGlobals { target_slot }
        | CodeInstruction::CompactSlot { target_slot, .. }
        | CodeInstruction::FindFunction { target_slot, .. }
        | CodeInstruction::CheckFunction { target_slot, .. }
        | CodeInstruction::CountArguments { target_slot, .. }
        | CodeInstruction::ListArguments { target_slot, .. }
        | CodeInstruction::ReadArgument { target_slot, .. } => vec![target_slot],
        // A function has a frame of its own, and one way to the script's:
        // `$GLOBALS` ([`add_outside_effect`]). The values it is given are
        // let go of.
        CodeInstruction::CallFound {
            target_slot,
            argument_slot,
            argument_count,
            ..
        } => {
            let mut written_slots = vec![target_slot];
            written_slots.extend(argument_slot..argument_slot + argument_count);
            written_slots
        }
        // Neither has a function of an extension, nor one it calls.
        CodeInstruction::CallExtension {
            target_slot,
            call_bits,
            argument_items,
            ..
        }
        | CodeInstruction::CallArray {
            target_slot,
            call_bits,
            argument_items,
            ..
        } => {
            let mut written_slots = vec![target_slot];
            written_slots.extend(
                argument_items
                    .iter()
                    .enumerate()
                    .filter(|&(argument_index, _)| call_bits >> argument_index & 1 != 0)
                    .filter_map(|(_, argument_operand)| argument_operand.find_slot()),
            );
            written_slots
        }
        CodeInstruction::CallExtensionSlots {
            target_slot,
            argument_slot,
            argument_count,
            ..
        } => {
            let mut written_slots = vec![target_slot];
            written_slots.extend(argument_slot..argument_slot + argument_count);
            written_slots
        }
        CodeInstruction::ChangeArray {
            target_slot,
            changed_slot,
            argument_slot,
            argument_count,
            ..
        } => {
            let mut written_slots = vec![changed_slot];
            written_slots.extend(argument_slot..argument_slot + argument_count);
            if target_slot != NO_RESULT_SLOT {
                written_slots.push(target_slot);
            }
            written_slots
        }
        // The runtime puts the values where the call's names say, and lets
        // go of none of them.
        CodeInstruction::CallNamed { target_slot, .. } => vec![target_slot],
        CodeInstruction::FillParameter { parameter_slot, .. }
        | CodeInstruction::StartDefault { parameter_slot, .. } => vec![parameter_slot],
        CodeInstruction::UnsetSlot { variable_slot, .. }
        | CodeInstruction::StepSlot { variable_slot, .. } => vec![variable_slot],
        CodeInstruction::SilenceStart { saved_slot } => vec![saved_slot],
        CodeInstruction::UsePointer {
            target_slot,
            source_operand,
            pointer_use,
            ..
        } => match source_operand {
            ValueOperand::SlotValue(array_slot) if pointer_use.is_moving() => {
                vec![target_slot, array_slot]
            }
            _ => vec![target_slot],
        },
        CodeInstruction::StartWalk { list_slot, .. } => vec![list_slot, list_slot + 1],
        CodeInstruction::WalkNext {
            list_slot,
            value_slot,
            key_slot,
            ..
        } => {
            let mut written_slots = vec![list_slot + 1, value_slot];
            if key_slot != NO_RESULT_SLOT {
                written_slots.push(key_slot);
            }
            written_slots
        }
        CodeInstruction::StartPlainWalk {
            list_slot,
            plain_slot,
            ..
        } => vec![list_slot, plain_slot],
        CodeInstruction::TurnPlainWalk {
            list_slot,
            value_slot,
            plain_slot,
            ..
        } => vec![list_slot, value_slot, plain_slot],
        CodeInstruction::StepInto {
            target_slot,
            variable_slot,
            ..
        } => vec![target_slot, variable_slot],
        CodeInstruction::WriteOffset {
            result_slot,
            container_slot,
            ..
        }
        | CodeInstruction::ChangePath {
            result_slot,
            container_slot,
            ..
        } => {
            let mut written_slots = vec![container_slot];
            if result_slot != NO_RESULT_SLOT {
                written_slots.push(result_slot);
            }
            written_slots
        }
        CodeInstruction::IncludeFile {
            file_index,
            target_slot,
            ..
        } if file_depth < MAX_FILE_DEPTH => {
            let mut written_slots = vec![target_slot];
            let file_block = &bytecode_program.block_items[file_index as usize];
            for &file_instruction in &file_block.instruction_items {
                match find_slot_effect(bytecode_program, file_instruction, file_depth + 1) {
                    SlotEffect::WrittenSlots(file_slots) => written_slots.extend(file_slots),
                    SlotEffect::AnySlot => return SlotEffect::AnySlot,
                }
                if written_slots.len() > MAX_LOOP_LENGTH {
                    return SlotEffect::AnySlot;
                }
            }
            written_slots
        }
        _ => return SlotEffect::AnySlot,
    })
}

/// The variables of the script's own frame that may change while
/// `code_instruction`, of that frame, runs a function: `$GLOBALS` in it
/// reaches them. An instruction that isn't in its faster form may warn,
/// which runs the error handler.
fn add_outside_effect(
    bytecode_program: &BytecodeProgram,
    code_instruction: CodeInstruction,
    slot_effect: SlotEffect,
) -> SlotEffect {
    let SlotEffect::WrittenSlots(mut written_slots) = slot_effect else {
        return slot_effect;
    };
    let is_quiet = matches!(
        code_instruction,
        CodeInstruction::JumpTo { .. }
            | CodeInstruction::PathKey { .. }
            | CodeInstruction::PrintText { .. }
            | CodeInstruction::RandomInto { .. }
            | CodeInstruction::JumpIfPresent { .. }
            | CodeInstruction::CopyValue {
                source_operand: ValueOperand::ConstantItem(_) | ValueOperand::ConstantValue(_),
                ..
            }
    );
    match &bytecode_program.outside_slot_items {
        _ if is_quiet => SlotEffect::WrittenSlots(written_slots),
        Some(outside_slots) => {
            written_slots.extend(outside_slots);
            SlotEffect::WrittenSlots(written_slots)
        }
        None => SlotEffect::AnySlot,
    }
}

/// The slots `code_instruction` writes in the frame it runs in; `None`
/// when it may write any of them.
pub fn list_written_slots(
    bytecode_program: &BytecodeProgram,
    code_instruction: CodeInstruction,
) -> Option<Vec<u32>> {
    match find_slot_effect(bytecode_program, code_instruction, 0) {
        SlotEffect::WrittenSlots(written_slots) => Some(written_slots),
        SlotEffect::AnySlot => None,
    }
}

/// Whether the second copy has a faster form for an instruction when the
/// slots of `whole_slots` hold whole numbers; what it writes is a whole
/// number then.
pub fn has_whole_form(code_instruction: CodeInstruction, whole_slots: &SlotSet) -> bool {
    match code_instruction {
        CodeInstruction::ArithmeticValue {
            arithmetic_operator,
            left_operand,
            right_operand,
            ..
        } => {
            gives_whole_number(arithmetic_operator)
                && whole_slots.has_operand(left_operand)
                && whole_slots.has_operand(right_operand)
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
        } => whole_slots.has_operand(left_operand) && whole_slots.has_operand(right_operand),
        CodeInstruction::StepSlot { variable_slot, .. }
        | CodeInstruction::StepInto { variable_slot, .. } => whole_slots.has_slot(variable_slot),
        CodeInstruction::CopyValue { source_operand, .. } => {
            whole_slots.has_operand(source_operand)
        }
        CodeInstruction::EchoValue { echo_operand } => {
            matches!(echo_operand, ValueOperand::SlotValue(_))
                && whole_slots.has_operand(echo_operand)
        }
        CodeInstruction::RandomInto {
            minimum_operand: ValueOperand::ConstantValue(_),
            maximum_operand: ValueOperand::ConstantValue(_),
            ..
        } => true,
        _ => false,
    }
}

/// Whether the operator gives a whole number for two whole numbers,
/// unless the ordinary code has to do it (a sum or a power that doesn't
/// fit, `%` by 0, a power below 0).
fn gives_whole_number(arithmetic_operator: ArithmeticOperator) -> bool {
    matches!(
        arithmetic_operator,
        ArithmeticOperator::AddOperator
            | ArithmeticOperator::SubtractOperator
            | ArithmeticOperator::MultiplyOperator
            | ArithmeticOperator::PowerOperator
            | ArithmeticOperator::BitNotOperator
            | ArithmeticOperator::ModuloOperator
            | ArithmeticOperator::BitAndOperator
            | ArithmeticOperator::BitOrOperator
            | ArithmeticOperator::BitXorOperator
            | ArithmeticOperator::ShiftLeftOperator
            | ArithmeticOperator::ShiftRightOperator
            | ArithmeticOperator::OrderOperator
    )
}

/// Whether what an instruction writes is most likely no whole number, so
/// that a loop is not written for the case where it is one.
fn gives_other_type(code_instruction: CodeInstruction) -> bool {
    match code_instruction {
        CodeInstruction::CopyValue { source_operand, .. } => {
            matches!(source_operand, ValueOperand::ConstantItem(_))
        }
        CodeInstruction::ArithmeticValue {
            arithmetic_operator,
            left_operand,
            right_operand,
            ..
        } => {
            !gives_whole_number(arithmetic_operator)
                || matches!(left_operand, ValueOperand::ConstantItem(_))
                || matches!(right_operand, ValueOperand::ConstantItem(_))
        }
        CodeInstruction::CastValue { cast_kind, .. } => cast_kind != CastKind::IntegerNumber,
        CodeInstruction::JoinParts { .. }
        | CodeInstruction::JoinValues { .. }
        | CodeInstruction::ReadOffset { .. }
        | CodeInstruction::CompareValues { .. }
        | CodeInstruction::NotValue { .. }
        | CodeInstruction::LoadPlacePath { .. }
        | CodeInstruction::CallExtension { .. }
        | CodeInstruction::CallArray { .. }
        | CodeInstruction::CallExtensionSlots { .. }
        | CodeInstruction::ChangeArray { .. } => true,
        _ => false,
    }
}

/// A loop, with the loops in it, that gets a second copy.
pub struct WholeLoop {
    /// Its instructions, from its first head to its last jump back.
    pub start_index: usize,
    pub end_index: usize,
    /// For each of them, the slots that hold whole numbers when it starts
    /// in the second copy; `None` for one the copy never reaches.
    set_items: Vec<Option<SlotSet>>,
    /// Whether a jump in the loop goes back to each of them.
    head_items: Vec<bool>,
    /// The slots the loop writes.
    written_slots: SlotSet,
}

impl WholeLoop {
    pub fn find_whole_slots(&self, instruction_index: usize) -> Option<&SlotSet> {
        self.set_items[instruction_index - self.start_index].as_ref()
    }

    pub fn is_head(&self, instruction_index: usize) -> bool {
        (self.start_index..=self.end_index).contains(&instruction_index)
            && self.head_items[instruction_index - self.start_index]
    }

    /// The slots to look at before the second copy starts at a head. The
    /// ones the loop never writes come first: if one is no whole number, it
    /// stays so, and the look ends there in each turn.
    pub fn find_head_slots(&self, head_index: usize) -> Vec<u32> {
        let mut head_slots: Vec<u32> = self
            .find_whole_slots(head_index)
            .map(|whole_slots| whole_slots.list_slots().collect())
            .unwrap_or_default();
        head_slots.sort_by_key(|&slot_index| self.written_slots.has_slot(slot_index));
        head_slots
    }
}

/// The loops of a block that are worth a second copy, in order; none is
/// in another.
pub fn find_whole_loops(bytecode_program: &BytecodeProgram, block_index: usize) -> Vec<WholeLoop> {
    let code_block = &bytecode_program.block_items[block_index];
    let instruction_items = &code_block.instruction_items;
    let slot_count = bytecode_program.frame_items[code_block.frame_index].slot_count as usize;
    // Loops that share instructions are one.
    let mut range_items: Vec<(usize, usize)> = Vec::new();
    for (instruction_index, &code_instruction) in instruction_items.iter().enumerate() {
        if let Some(target_index) = find_jump_target(code_instruction)
            && target_index as usize <= instruction_index
        {
            let mut start_index = target_index as usize;
            while let Some(&(earlier_start, earlier_end)) = range_items.last()
                && earlier_end >= start_index
            {
                start_index = start_index.min(earlier_start);
                range_items.pop();
            }
            range_items.push((start_index, instruction_index));
        }
    }
    let mut other_slots = SlotSet::create_empty(slot_count);
    if !range_items.is_empty() {
        for &code_instruction in instruction_items {
            if gives_other_type(code_instruction)
                && let SlotEffect::WrittenSlots(written_slots) =
                    find_slot_effect(bytecode_program, code_instruction, 0)
            {
                for slot_index in written_slots {
                    other_slots.add_slot(slot_index);
                }
            }
        }
    }
    range_items
        .into_iter()
        .filter_map(|(start_index, end_index)| {
            analyze_loop(
                bytecode_program,
                &instruction_items[start_index..=end_index],
                (start_index, slot_count),
                code_block.frame_index == 0,
                &other_slots,
            )
        })
        .take(MAX_LOOP_COUNT)
        .collect()
}

/// The second copy of the loop made of `loop_items`, the first of them at
/// `start_index`; `None` when too little of it has a faster form.
fn analyze_loop(
    bytecode_program: &BytecodeProgram,
    loop_items: &[CodeInstruction],
    (start_index, slot_count): (usize, usize),
    is_script_frame: bool,
    other_slots: &SlotSet,
) -> Option<WholeLoop> {
    let loop_length = loop_items.len();
    if loop_length > MAX_LOOP_LENGTH || (loop_length + 1) * slot_count.div_ceil(64) > MAX_SET_WORDS
    {
        return None;
    }
    let effect_items: Vec<SlotEffect> = loop_items
        .iter()
        .map(|&code_instruction| find_slot_effect(bytecode_program, code_instruction, 0))
        .collect();
    // Those of an instruction that isn't in its faster form.
    let slow_effect_items: Option<Vec<SlotEffect>> = (is_script_frame
        && bytecode_program
            .outside_slot_items
            .as_ref()
            .is_none_or(|outside_slots| !outside_slots.is_empty()))
    .then(|| {
        loop_items
            .iter()
            .zip(&effect_items)
            .map(|(&code_instruction, slot_effect)| {
                add_outside_effect(bytecode_program, code_instruction, slot_effect.clone())
            })
            .collect()
    });
    let mut head_items = vec![false; loop_length];
    for (item_index, &code_instruction) in loop_items.iter().enumerate() {
        if let Some(target_index) = find_jump_target(code_instruction)
            && let Some(target_item) = (target_index as usize).checked_sub(start_index)
            && target_item <= item_index
        {
            head_items[target_item] = true;
        }
    }
    // At a head, the variables the loop works out whole numbers with or
    // keeps them in: the ones worth a look.
    let mut head_set = SlotSet::create_empty(slot_count);
    let mut written_slots = SlotSet::create_empty(slot_count);
    for (&code_instruction, slot_effect) in loop_items.iter().zip(&effect_items) {
        let (used_operands, target_slot) = match code_instruction {
            CodeInstruction::ArithmeticValue {
                target_slot,
                left_operand,
                right_operand,
                ..
            } => ([Some(left_operand), Some(right_operand)], Some(target_slot)),
            CodeInstruction::JumpIfLess {
                left_operand,
                right_operand,
                ..
            }
            | CodeInstruction::JumpIfCompare {
                left_operand,
                right_operand,
                ..
            } if !matches!(left_operand, ValueOperand::ConstantItem(_))
                && !matches!(right_operand, ValueOperand::ConstantItem(_)) =>
            {
                ([Some(left_operand), Some(right_operand)], None)
            }
            CodeInstruction::StepSlot { variable_slot, .. } => ([None, None], Some(variable_slot)),
            CodeInstruction::StepInto {
                variable_slot,
                target_slot,
                ..
            } => (
                [Some(ValueOperand::SlotValue(variable_slot)), None],
                Some(target_slot),
            ),
            CodeInstruction::RandomInto { target_slot, .. }
            | CodeInstruction::CopyValue { target_slot, .. } => ([None, None], Some(target_slot)),
            _ => ([None, None], None),
        };
        for used_operand in used_operands.into_iter().flatten() {
            if let ValueOperand::SlotValue(slot_index) = used_operand {
                head_set.add_slot(slot_index);
            }
        }
        if let Some(target_slot) = target_slot {
            head_set.add_slot(target_slot);
        }
        if let SlotEffect::WrittenSlots(effect_slots) = slot_effect {
            for &slot_index in effect_slots {
                written_slots.add_slot(slot_index);
            }
        }
    }
    for slot_index in other_slots.list_slots() {
        head_set.remove_slot(slot_index);
    }
    // What holds at each instruction: first as much as can, then less
    // where a way to it has less, until nothing changes.
    let mut set_items: Vec<Option<SlotSet>> = head_items
        .iter()
        .map(|&is_head| is_head.then(|| head_set.clone()))
        .collect();
    let mut pass_count = 0;
    loop {
        let mut is_changed = false;
        for (item_index, &code_instruction) in loop_items.iter().enumerate() {
            let Some(mut whole_slots) = set_items[item_index].clone() else {
                continue;
            };
            let slot_effect = match &slow_effect_items {
                Some(slow_effect_items) if !has_whole_form(code_instruction, &whole_slots) => {
                    &slow_effect_items[item_index]
                }
                _ => &effect_items[item_index],
            };
            apply_effect(code_instruction, slot_effect, &mut whole_slots);
            let next_item = (!is_path_end(code_instruction)).then_some(item_index + 1);
            let jump_item = find_jump_target(code_instruction)
                .and_then(|target_index| (target_index as usize).checked_sub(start_index));
            for reached_item in [next_item, jump_item].into_iter().flatten() {
                match set_items.get_mut(reached_item) {
                    // Out of the loop.
                    None => {}
                    Some(reached_set @ None) => {
                        *reached_set = Some(whole_slots.clone());
                        is_changed = true;
                    }
                    Some(Some(reached_set)) => is_changed |= reached_set.keep_common(&whole_slots),
                }
            }
        }
        if !is_changed {
            break;
        }
        pass_count += 1;
        if pass_count > MAX_PASS_COUNT {
            return None;
        }
    }
    let faster_count = loop_items
        .iter()
        .zip(&set_items)
        .filter(|&(&code_instruction, whole_slots)| {
            !matches!(
                code_instruction,
                CodeInstruction::EchoValue { .. } | CodeInstruction::RandomInto { .. }
            ) && whole_slots
                .as_ref()
                .is_some_and(|whole_slots| has_whole_form(code_instruction, whole_slots))
        })
        .count();
    (faster_count >= 2 && faster_count * 4 >= loop_length).then_some(WholeLoop {
        start_index,
        end_index: start_index + loop_length - 1,
        set_items,
        head_items,
        written_slots,
    })
}

/// What holds after an instruction, from what holds before it.
fn apply_effect(
    code_instruction: CodeInstruction,
    slot_effect: &SlotEffect,
    whole_slots: &mut SlotSet,
) {
    let is_whole = has_whole_form(code_instruction, whole_slots)
        || matches!(code_instruction, CodeInstruction::RandomInto { .. });
    match slot_effect {
        SlotEffect::AnySlot => whole_slots.word_items.fill(0),
        SlotEffect::WrittenSlots(written_slots) => {
            for &slot_index in written_slots {
                if is_whole {
                    whole_slots.add_slot(slot_index);
                } else {
                    whole_slots.remove_slot(slot_index);
                }
            }
            // The only slot it writes itself, whatever its handler did.
            if let CodeInstruction::CastValue {
                cast_kind: CastKind::IntegerNumber,
                target_slot,
                ..
            } = code_instruction
            {
                whole_slots.add_slot(target_slot);
            }
        }
    }
}

/// Whether the instruction after this one is never the next to run.
fn is_path_end(code_instruction: CodeInstruction) -> bool {
    matches!(
        code_instruction,
        CodeInstruction::JumpTo { .. }
            | CodeInstruction::ReturnValue { .. }
            | CodeInstruction::ReturnFromFile { .. }
            | CodeInstruction::StopUnmatched { .. }
            | CodeInstruction::StopReturn { .. }
            | CodeInstruction::EnterBody { .. }
    )
}
