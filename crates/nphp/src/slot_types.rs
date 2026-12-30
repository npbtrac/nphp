//! Which types each slot of a block can hold, for compiled programs
//! ([`crate::native_compiler`]): code for a value whose type is known
//! needs no look at it, and none for the types it can't have.
//!
//! Two answers, each from what the instructions give, whatever the
//! values are:
//!
//! - what a slot can hold anywhere ([`SlotTypes::find_slot_set`]), from
//!   every instruction that writes it. It also holds for the memory of a
//!   slot whose write was left out ([`SlotTypes::find_sole_reader`]);
//! - what an operand holds where an instruction reads it
//!   ([`SlotTypes::find_slot_fact`]), from the ways that lead there, with
//!   the range of a whole number: a product of small numbers stays one.
//!
//! As in [`crate::whole_loops`], a function has one way to the slots of
//! another frame, `$GLOBALS`: nothing is known of the script's variables
//! that one writes ([`BytecodeProgram::outside_slot_items`]) once an
//! instruction ran that may call a function ([`is_quiet_instruction`]).
//! An instruction that writes a variable found by its name leaves nothing
//! known of the frame's variables, but what is in its temporary slots
//! stays known. Only in a frame that runs code which arrives nothing is
//! known of any slot.

use crate::extension_registry::find_entry;
use crate::native_compiler::list_read_slots;
use crate::script_bytecode::{
    BytecodeProgram, CodeInstruction, NO_RESULT_SLOT, ValueOperand, find_array_types,
    find_jump_target,
};
use crate::script_program::ScriptConstant;
use crate::value_rules::{
    ABSOLUTE_FUNCTION, ArithmeticOperator, CONVERT_BASE_FUNCTION, CastKind, ComparisonOperator,
    DIVIDE_WHOLE_FUNCTION, FIRST_ARRAY_FUNCTION, GREATEST_PAIR_FUNCTION, IS_FINITE_FUNCTION,
    IS_INFINITE_FUNCTION, IS_NAN_FUNCTION, LEAST_PAIR_FUNCTION, MERSENNE_RAND_FUNCTION,
    RAISE_FUNCTION, READ_BINARY_FUNCTION, READ_HEX_FUNCTION, READ_OCTAL_FUNCTION, ScopeUse,
    WRITE_BINARY_FUNCTION, WRITE_HEX_FUNCTION, WRITE_OCTAL_FUNCTION,
};
use crate::value_types::TypeSet;
use crate::whole_loops::list_written_slots;

/// The most facts the ways through a block keep, and the most words of
/// slots that are still read: past them only [`SlotTypes::find_slot_set`]
/// is known.
const MAX_FACT_COUNT: usize = 64 * 1024;
const MAX_LIVE_WORDS: usize = 128 * 1024;
/// How far ahead a value's only reader is looked for.
const MAX_READER_DISTANCE: usize = 12;

/// Types a value may have, a bit each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotKinds(u8);

impl SlotKinds {
    pub const NO_KIND: SlotKinds = SlotKinds(0);
    /// What a temporary slot holds before its first write; nothing reads
    /// it.
    pub const UNWRITTEN_SLOT: SlotKinds = SlotKinds(1);
    /// No value yet, or `null`, which a variable holds once it was read
    /// with none.
    pub const UNSET_SLOT: SlotKinds = SlotKinds(1 | 2);
    pub const BOOLEAN_VALUE: SlotKinds = SlotKinds(4);
    pub const WHOLE_NUMBER: SlotKinds = SlotKinds(8);
    pub const FLOAT_NUMBER: SlotKinds = SlotKinds(16);
    /// A string or an array: what counts its uses, and is let go of.
    pub const COUNTED_VALUE: SlotKinds = SlotKinds(32);
    /// A whole number or a float.
    pub const ANY_NUMBER: SlotKinds = SlotKinds(8 | 16);
    pub const ANY_TYPE: SlotKinds = SlotKinds(u8::MAX);

    pub const fn join_set(self, other_set: SlotKinds) -> SlotKinds {
        SlotKinds(self.0 | other_set.0)
    }

    /// Whether a value of these types may be one of `other_set`.
    pub fn may_be(self, other_set: SlotKinds) -> bool {
        self.0 & other_set.0 != 0
    }

    /// Whether a value of these types is surely one of `other_set`.
    pub fn is_only(self, other_set: SlotKinds) -> bool {
        self.0 != 0 && self.0 & !other_set.0 == 0
    }
}

/// What is known of a value: its types, and where it is a whole number,
/// the least and the greatest it can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotFact {
    pub type_set: SlotKinds,
    pub low_value: i64,
    pub high_value: i64,
    /// The float it is, as bits, when the script writes that very one.
    pub float_bits: Option<u64>,
}

impl SlotFact {
    pub const ANY_VALUE: SlotFact = SlotFact::create_fact(SlotKinds::ANY_TYPE);

    const fn create_fact(type_set: SlotKinds) -> SlotFact {
        SlotFact {
            type_set,
            low_value: i64::MIN,
            high_value: i64::MAX,
            float_bits: None,
        }
    }

    pub const fn create_range(low_value: i64, high_value: i64) -> SlotFact {
        SlotFact {
            type_set: SlotKinds::WHOLE_NUMBER,
            low_value,
            high_value,
            float_bits: None,
        }
    }

    pub fn create_float(float_value: f64) -> SlotFact {
        SlotFact {
            float_bits: Some(float_value.to_bits()),
            ..SlotFact::create_fact(SlotKinds::FLOAT_NUMBER)
        }
    }

    /// A range worked out in 128 bits: a float too where it goes past 64.
    fn create_wide(low_value: i128, high_value: i128) -> SlotFact {
        match (i64::try_from(low_value), i64::try_from(high_value)) {
            (Ok(low_value), Ok(high_value)) => SlotFact::create_range(low_value, high_value),
            _ => SlotFact::create_fact(SlotKinds::ANY_NUMBER),
        }
    }

    pub fn is_whole(self) -> bool {
        self.type_set.is_only(SlotKinds::WHOLE_NUMBER)
    }

    pub fn is_float(self) -> bool {
        self.type_set.is_only(SlotKinds::FLOAT_NUMBER)
    }

    pub fn is_number(self) -> bool {
        self.type_set.is_only(SlotKinds::ANY_NUMBER)
    }

    pub fn is_boolean(self) -> bool {
        self.type_set.is_only(SlotKinds::BOOLEAN_VALUE)
    }

    /// Whether it is surely a whole number from `low_value` to `high_value`.
    pub fn is_within(self, low_value: i64, high_value: i64) -> bool {
        self.is_whole() && self.low_value >= low_value && self.high_value <= high_value
    }

    /// The number the script writes, for certain: as a float.
    pub fn find_written_float(self) -> Option<f64> {
        if self.is_whole() && self.low_value == self.high_value {
            return Some(self.low_value as f64);
        }
        self.float_bits
            .filter(|_| self.is_float())
            .map(f64::from_bits)
    }

    /// What holds where two ways meet; a range that differs is given up,
    /// so that a loop's counter doesn't take a pass for each turn.
    fn join_fact(self, other_fact: SlotFact) -> SlotFact {
        let type_set = self.type_set.join_set(other_fact.type_set);
        let has_whole = |slot_fact: SlotFact| slot_fact.type_set.may_be(SlotKinds::WHOLE_NUMBER);
        let (low_value, high_value) = match (has_whole(self), has_whole(other_fact)) {
            (true, false) => (self.low_value, self.high_value),
            (false, true) => (other_fact.low_value, other_fact.high_value),
            _ if self.low_value <= other_fact.low_value
                && self.high_value >= other_fact.high_value =>
            {
                (self.low_value, self.high_value)
            }
            _ => (i64::MIN, i64::MAX),
        };
        SlotFact {
            type_set,
            low_value,
            high_value,
            float_bits: self
                .float_bits
                .filter(|_| self.float_bits == other_fact.float_bits),
        }
    }

    /// The least and the greatest of both facts, for `min` and `max`.
    fn cover_both(self, other_fact: SlotFact) -> SlotFact {
        SlotFact {
            low_value: self.low_value.min(other_fact.low_value),
            high_value: self.high_value.max(other_fact.high_value),
            ..SlotFact::create_fact(self.type_set.join_set(other_fact.type_set))
        }
    }
}

/// The types of a block's slots.
#[derive(Debug, Default)]
pub struct SlotTypes {
    /// What each slot can hold, in every block of the frame; empty when an
    /// instruction may write any slot.
    slot_set_items: Vec<SlotKinds>,
    /// For each instruction, where its slots' facts start in `fact_items`.
    fact_offsets: Vec<u32>,
    /// Before each instruction, the slots it reads or writes.
    fact_items: Vec<(u32, SlotFact)>,
    /// The divisions whose quotient is made a float at once, by the
    /// instruction's index, in order ([`SlotTypes::is_wanted_float`]).
    float_divisions: Vec<usize>,
    live_slots: LiveSlots,
    /// The slots a function may write while an instruction of the block
    /// runs, a call or one that warns ([`list_outside_slots`]).
    outside_slots: Vec<u32>,
    /// The frame's variables: its first slots.
    variable_count: u32,
    /// Whether each instruction surely runs no function; empty when the
    /// facts are not known.
    quiet_items: Vec<bool>,
}

impl SlotTypes {
    /// Works them out for the block `block_index`, whose calls by the
    /// script's own name are of the functions `callee_items` (by
    /// instruction), and whose first `parameter_count` slots are a
    /// function's parameters.
    pub fn create_types(
        bytecode_program: &BytecodeProgram,
        (block_index, parameter_count): (usize, u32),
        find_callee: &dyn Fn(&[CodeInstruction], usize) -> Option<i64>,
        gives_float: &dyn Fn(i64) -> bool,
    ) -> SlotTypes {
        let callee_rules = CalleeRules {
            find_callee,
            gives_float,
        };
        let slot_set_items = find_slot_sets(
            bytecode_program,
            (block_index, parameter_count),
            &callee_rules,
        );
        let mut slot_types = SlotTypes {
            live_slots: LiveSlots::find_live_slots(bytecode_program, block_index),
            slot_set_items,
            outside_slots: list_outside_slots(bytecode_program, block_index),
            variable_count: find_variable_count(bytecode_program, block_index),
            ..SlotTypes::default()
        };
        if !slot_types.slot_set_items.is_empty() {
            slot_types.find_block_facts(bytecode_program, block_index, &callee_rules);
        }
        slot_types
    }

    /// What a slot can hold anywhere.
    pub fn find_slot_set(&self, slot_index: u32) -> SlotKinds {
        self.slot_set_items
            .get(slot_index as usize)
            .copied()
            .unwrap_or(SlotKinds::ANY_TYPE)
    }

    /// What `slot_index` holds when the instruction starts, which reads or
    /// writes it.
    pub fn find_slot_fact(&self, instruction_index: usize, slot_index: u32) -> SlotFact {
        let fact_range = self
            .fact_offsets
            .get(instruction_index)
            .zip(self.fact_offsets.get(instruction_index + 1))
            .map(|(&start_offset, &end_offset)| start_offset as usize..end_offset as usize);
        fact_range
            .and_then(|fact_range| self.fact_items.get(fact_range))
            .and_then(|fact_items| {
                fact_items
                    .iter()
                    .find(|&&(fact_slot, _)| fact_slot == slot_index)
            })
            .map_or(
                SlotFact::create_fact(self.find_slot_set(slot_index)),
                |&(_, slot_fact)| slot_fact,
            )
    }

    /// Whether the variable `slot_index`, which the instruction writes,
    /// surely holds no string or array when it does.
    pub fn is_plain_before(&self, instruction_index: usize, slot_index: u32) -> bool {
        slot_index < self.variable_count
            && (self.quiet_items.get(instruction_index) == Some(&true)
                || !self.outside_slots.contains(&slot_index))
            && !self
                .find_slot_fact(instruction_index, slot_index)
                .type_set
                .may_be(SlotKinds::COUNTED_VALUE)
    }

    /// Whether the division at `instruction_index` gives a float even where
    /// it comes out even: only what takes floats reads it.
    pub fn is_float_division(&self, instruction_index: usize) -> bool {
        self.float_divisions
            .binary_search(&instruction_index)
            .is_ok()
    }

    /// The only instruction that reads what the one at `writer_index` puts
    /// in the temporary slot `slot_index`, when nothing jumps or is jumped
    /// to in between, and nothing reads it afterwards.
    pub fn find_sole_reader(
        &self,
        bytecode_program: &BytecodeProgram,
        (instruction_items, unjumped_items): (&[CodeInstruction], &[bool]),
        writer_index: usize,
        slot_index: u32,
    ) -> Option<usize> {
        for reader_index in writer_index + 1..=writer_index + MAX_READER_DISTANCE {
            let code_instruction = *instruction_items.get(reader_index)?;
            if unjumped_items.get(reader_index) != Some(&true) {
                return None;
            }
            if reads_slot(bytecode_program, code_instruction, slot_index) {
                let is_read_again = [
                    Some(reader_index + 1),
                    find_jump_target(code_instruction).map(|target_index| target_index as usize),
                ]
                .into_iter()
                .flatten()
                .any(|next_index| self.live_slots.is_live(next_index, slot_index));
                return (!is_read_again).then_some(reader_index);
            }
            if find_jump_target(code_instruction).is_some() {
                return None;
            }
        }
        None
    }

    /// Fills in the facts before each instruction: first what holds where
    /// jumps lead, then each instruction in order.
    fn find_block_facts(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        callee_rules: &CalleeRules,
    ) {
        let instruction_items = &bytecode_program.block_items[block_index].instruction_items;
        let slot_count = self.slot_set_items.len();
        let mut head_items = vec![false; instruction_items.len() + 1];
        for &code_instruction in instruction_items {
            if let Some(target_index) = find_jump_target(code_instruction) {
                head_items[target_index as usize] = true;
            }
        }
        let head_count = head_items.iter().filter(|&&is_head| is_head).count();
        if (head_count + 1) * slot_count > MAX_FACT_COUNT {
            return;
        }
        let start_facts: Vec<SlotFact> = self
            .slot_set_items
            .iter()
            .map(|&type_set| SlotFact::create_fact(type_set))
            .collect();
        let mut head_facts: Vec<Option<Vec<SlotFact>>> = vec![None; instruction_items.len() + 1];
        // Each head's facts only ever get wider, so this ends.
        let mut waiting_items = vec![0usize];
        if head_items[0] {
            head_facts[0] = Some(start_facts.clone());
        }
        while let Some(start_index) = waiting_items.pop() {
            let mut slot_facts = head_facts[start_index]
                .clone()
                .unwrap_or_else(|| start_facts.clone());
            let mut instruction_index = start_index;
            while let Some(&code_instruction) = instruction_items.get(instruction_index) {
                let jump_facts = self.apply_instruction(
                    bytecode_program,
                    (instruction_items, instruction_index),
                    callee_rules,
                    &mut slot_facts,
                );
                if let Some(target_index) = find_jump_target(code_instruction) {
                    let target_index = target_index as usize;
                    if join_head(
                        &mut head_facts[target_index],
                        jump_facts.as_ref().unwrap_or(&slot_facts),
                    ) {
                        waiting_items.push(target_index);
                    }
                }
                instruction_index += 1;
                if is_path_end(code_instruction) {
                    break;
                }
                if head_items[instruction_index] {
                    if join_head(&mut head_facts[instruction_index], &slot_facts) {
                        waiting_items.push(instruction_index);
                    }
                    break;
                }
            }
        }
        // `None` on a way nothing takes: whatever is written there.
        let mut slot_facts = Some(start_facts);
        for (instruction_index, &code_instruction) in instruction_items.iter().enumerate() {
            self.fact_offsets.push(self.fact_items.len() as u32);
            if head_items[instruction_index] {
                slot_facts.clone_from(&head_facts[instruction_index]);
            }
            let Some(known_facts) = &mut slot_facts else {
                self.quiet_items.push(false);
                continue;
            };
            self.quiet_items
                .push(is_quiet_instruction(code_instruction, &|value_operand| {
                    read_operand(bytecode_program, known_facts, value_operand)
                }));
            for slot_index in list_touched_slots(bytecode_program, code_instruction) {
                if let Some(&slot_fact) = known_facts.get(slot_index as usize) {
                    self.fact_items.push((slot_index, slot_fact));
                }
            }
            if self.divides_floats(
                bytecode_program,
                (instruction_items, instruction_index),
                callee_rules,
                known_facts,
            ) {
                self.float_divisions.push(instruction_index);
            }
            self.apply_instruction(
                bytecode_program,
                (instruction_items, instruction_index),
                callee_rules,
                known_facts,
            );
            if is_path_end(code_instruction) {
                slot_facts = None;
            }
        }
        self.fact_offsets.push(self.fact_items.len() as u32);
    }

    /// Changes `slot_facts` to what holds after an instruction; for a jump
    /// whose comparison says more, gives what holds where it goes.
    fn apply_instruction(
        &self,
        bytecode_program: &BytecodeProgram,
        (instruction_items, instruction_index): (&[CodeInstruction], usize),
        callee_rules: &CalleeRules,
        slot_facts: &mut [SlotFact],
    ) -> Option<Vec<SlotFact>> {
        let code_instruction = instruction_items[instruction_index];
        let read_fact = |value_operand| read_operand(bytecode_program, slot_facts, value_operand);
        let is_quiet = is_quiet_instruction(code_instruction, &read_fact);
        let mut given_fact = find_given_fact(
            code_instruction,
            &read_fact,
            &|argument_slot| slot_facts.get(argument_slot as usize).copied(),
            callee_rules.find_number(instruction_items, instruction_index),
            callee_rules,
        );
        if self.divides_floats(
            bytecode_program,
            (instruction_items, instruction_index),
            callee_rules,
            slot_facts,
        ) {
            given_fact = Some(SlotFact::create_fact(SlotKinds::FLOAT_NUMBER));
        }
        let (compared_operator, left_operand, right_operand, jump_when) = match code_instruction {
            CodeInstruction::JumpIfLess {
                left_operand,
                right_operand,
                ..
            } => (
                ComparisonOperator::IsLess,
                left_operand,
                right_operand,
                true,
            ),
            CodeInstruction::JumpIfCompare {
                comparison_operator,
                left_operand,
                right_operand,
                jump_when,
                ..
            } => (comparison_operator, left_operand, right_operand, jump_when),
            _ => {
                self.write_facts(bytecode_program, code_instruction, given_fact, slot_facts);
                if !is_quiet {
                    forget_slots(self.outside_slots.iter().copied(), slot_facts);
                }
                return None;
            }
        };
        if !is_quiet {
            forget_slots(self.outside_slots.iter().copied(), slot_facts);
        }
        let (ValueOperand::SlotValue(left_slot), ValueOperand::ConstantValue(right_number)) =
            (left_operand, right_operand)
        else {
            return None;
        };
        let left_fact = *slot_facts.get(left_slot as usize)?;
        if !left_fact.is_whole() {
            return None;
        }
        let mut jump_facts = slot_facts.to_vec();
        for (known_facts, is_true) in [(&mut jump_facts[..], jump_when), (slot_facts, !jump_when)] {
            let known_fact = &mut known_facts[left_slot as usize];
            let (low_value, high_value) = match (compared_operator, is_true) {
                (ComparisonOperator::IsLess, true)
                | (ComparisonOperator::IsGreaterOrEqual, false) => {
                    (i64::MIN, right_number.saturating_sub(1))
                }
                (ComparisonOperator::IsLess, false)
                | (ComparisonOperator::IsGreaterOrEqual, true) => (right_number, i64::MAX),
                (ComparisonOperator::IsLessOrEqual, true)
                | (ComparisonOperator::IsGreater, false) => (i64::MIN, right_number),
                (ComparisonOperator::IsLessOrEqual, false)
                | (ComparisonOperator::IsGreater, true) => {
                    (right_number.saturating_add(1), i64::MAX)
                }
                _ => continue,
            };
            let low_value = known_fact.low_value.max(low_value);
            let high_value = known_fact.high_value.min(high_value);
            // An empty range is a way nothing takes.
            if low_value <= high_value {
                (known_fact.low_value, known_fact.high_value) = (low_value, high_value);
            }
        }
        Some(jump_facts)
    }

    fn write_facts(
        &self,
        bytecode_program: &BytecodeProgram,
        code_instruction: CodeInstruction,
        given_fact: Option<SlotFact>,
        slot_facts: &mut [SlotFact],
    ) {
        if let CodeInstruction::StepInto {
            target_slot,
            variable_slot,
            step_direction,
        } = code_instruction
            && let Some(&variable_fact) = slot_facts.get(variable_slot as usize)
        {
            let set_fact = SlotFact::create_fact(self.find_slot_set(target_slot));
            // `$count = $count++` leaves the value before.
            slot_facts[variable_slot as usize] = find_step_fact(variable_fact, step_direction);
            if let Some(target_fact) = slot_facts.get_mut(target_slot as usize) {
                *target_fact = if variable_fact.is_number() {
                    variable_fact
                } else {
                    set_fact
                };
            }
            return;
        }
        let (written_slots, is_any_variable) =
            list_block_writes(bytecode_program, code_instruction).unwrap_or_default();
        for slot_index in written_slots {
            let slot_set = self.find_slot_set(slot_index);
            if let Some(slot_fact) = slot_facts.get_mut(slot_index as usize) {
                *slot_fact = match given_fact {
                    Some(given_fact) if find_target_slot(code_instruction) == Some(slot_index) => {
                        given_fact
                    }
                    // A function on numbers only reads the values it gets.
                    Some(_) if matches!(code_instruction, CodeInstruction::CallFound { .. }) => {
                        continue;
                    }
                    _ => SlotFact::create_fact(slot_set),
                };
            }
        }
        if is_any_variable {
            forget_slots(0..self.variable_count, slot_facts);
        }
    }

    /// Whether an instruction divides two whole numbers for a function that
    /// takes a float, so that it is written as a division of floats. The
    /// result's type and how it is written both follow from this.
    fn divides_floats(
        &self,
        bytecode_program: &BytecodeProgram,
        (instruction_items, instruction_index): (&[CodeInstruction], usize),
        callee_rules: &CalleeRules,
        slot_facts: &[SlotFact],
    ) -> bool {
        let CodeInstruction::ArithmeticValue {
            arithmetic_operator: ArithmeticOperator::DivideOperator,
            left_operand,
            right_operand,
            target_slot,
        } = instruction_items[instruction_index]
        else {
            return false;
        };
        let read_fact = |value_operand| read_operand(bytecode_program, slot_facts, value_operand);
        divides_as_float(read_fact(left_operand), read_fact(right_operand))
            && self.is_wanted_float(
                bytecode_program,
                (instruction_items, instruction_index),
                callee_rules,
                target_slot,
            )
    }

    /// Whether what a division puts in the temporary slot `target_slot`
    /// goes only to a function that takes it as a float, whichever number
    /// it is.
    fn is_wanted_float(
        &self,
        bytecode_program: &BytecodeProgram,
        (instruction_items, instruction_index): (&[CodeInstruction], usize),
        callee_rules: &CalleeRules,
        target_slot: u32,
    ) -> bool {
        for reader_index in instruction_index + 1
            ..(instruction_index + MAX_READER_DISTANCE).min(instruction_items.len())
        {
            let code_instruction = instruction_items[reader_index];
            if find_jump_target(code_instruction).is_some() {
                return false;
            }
            if !reads_slot(bytecode_program, code_instruction, target_slot) {
                continue;
            }
            let CodeInstruction::CallFound {
                argument_slot,
                argument_count: argument_count @ 1..=2,
                ..
            } = code_instruction
            else {
                return false;
            };
            // The other value a number too: an error would show both.
            return callee_rules
                .find_number(instruction_items, reader_index)
                .is_some_and(|own_number| {
                    (callee_rules.gives_float)(own_number) && own_number != RAISE_FUNCTION
                })
                && (argument_slot..argument_slot + argument_count).all(|value_slot| {
                    self.find_slot_set(value_slot)
                        .is_only(SlotKinds::ANY_NUMBER.join_set(SlotKinds::UNSET_SLOT))
                })
                && !self.live_slots.is_live(reader_index + 1, target_slot);
        }
        false
    }
}

/// What the script's calls of nphp's own functions are, as the compiler
/// finds them.
struct CalleeRules<'rules> {
    find_callee: &'rules dyn Fn(&[CodeInstruction], usize) -> Option<i64>,
    gives_float: &'rules dyn Fn(i64) -> bool,
}

impl CalleeRules<'_> {
    fn find_number(
        &self,
        instruction_items: &[CodeInstruction],
        instruction_index: usize,
    ) -> Option<i64> {
        matches!(
            instruction_items[instruction_index],
            CodeInstruction::CallFound { .. }
        )
        .then(|| (self.find_callee)(instruction_items, instruction_index))
        .flatten()
    }
}

/// The temporary slots that are read again before they are written, when
/// each instruction starts.
#[derive(Debug, Default)]
struct LiveSlots {
    /// The variables, which are always taken as read again.
    variable_count: u32,
    word_count: usize,
    /// `word_count` words per instruction, and for the block's end; empty
    /// when there would be too many.
    word_items: Vec<u64>,
}

impl LiveSlots {
    fn is_live(&self, instruction_index: usize, slot_index: u32) -> bool {
        let word_index = slot_index as usize / 64;
        slot_index < self.variable_count
            || word_index >= self.word_count
            || self
                .word_items
                .get(instruction_index * self.word_count + word_index)
                .is_none_or(|&live_word| live_word & (1 << (slot_index % 64)) != 0)
    }

    fn find_live_slots(bytecode_program: &BytecodeProgram, block_index: usize) -> LiveSlots {
        let code_block = &bytecode_program.block_items[block_index];
        let instruction_items = &code_block.instruction_items;
        let frame_layout = &bytecode_program.frame_items[code_block.frame_index];
        let word_count = (frame_layout.slot_count as usize).div_ceil(64);
        let mut live_slots = LiveSlots {
            variable_count: frame_layout.variable_count,
            word_count,
            word_items: Vec::new(),
        };
        if (instruction_items.len() + 1) * word_count > MAX_LIVE_WORDS {
            return live_slots;
        }
        live_slots.word_items = vec![0; (instruction_items.len() + 1) * word_count];
        let mut live_words = vec![0u64; word_count];
        loop {
            let mut is_changed = false;
            for (instruction_index, &code_instruction) in instruction_items.iter().enumerate().rev()
            {
                live_words.fill(0);
                let next_item = (!is_path_end(code_instruction)).then_some(instruction_index + 1);
                let jump_item =
                    find_jump_target(code_instruction).map(|target_index| target_index as usize);
                for next_index in [next_item, jump_item].into_iter().flatten() {
                    let next_words =
                        &live_slots.word_items[next_index * word_count..][..word_count];
                    for (live_word, next_word) in live_words.iter_mut().zip(next_words) {
                        *live_word |= next_word;
                    }
                }
                if let Some(target_slot) = find_target_slot(code_instruction) {
                    live_words[target_slot as usize / 64] &= !(1 << (target_slot % 64));
                }
                for read_slot in list_read_slots(bytecode_program, code_instruction) {
                    // One of the script's own variables may be past this
                    // frame's slots.
                    if let Some(live_word) = live_words.get_mut(read_slot as usize / 64) {
                        *live_word |= 1 << (read_slot % 64);
                    }
                }
                let own_words =
                    &mut live_slots.word_items[instruction_index * word_count..][..word_count];
                if own_words != live_words {
                    own_words.copy_from_slice(&live_words);
                    is_changed = true;
                }
            }
            if !is_changed {
                return live_slots;
            }
        }
    }
}

/// Adds what a way brings to what holds at a head; whether that changed.
fn join_head(head_facts: &mut Option<Vec<SlotFact>>, slot_facts: &[SlotFact]) -> bool {
    let Some(head_facts) = head_facts else {
        *head_facts = Some(slot_facts.to_vec());
        return true;
    };
    let mut is_changed = false;
    for (head_fact, &slot_fact) in head_facts.iter_mut().zip(slot_facts) {
        let joined_fact = head_fact.join_fact(slot_fact);
        is_changed |= joined_fact != *head_fact;
        *head_fact = joined_fact;
    }
    is_changed
}

fn forget_slots(slot_items: impl Iterator<Item = u32>, slot_facts: &mut [SlotFact]) {
    for slot_index in slot_items {
        if let Some(slot_fact) = slot_facts.get_mut(slot_index as usize) {
            *slot_fact = SlotFact::ANY_VALUE;
        }
    }
}

fn find_variable_count(bytecode_program: &BytecodeProgram, block_index: usize) -> u32 {
    bytecode_program.frame_items[bytecode_program.block_items[block_index].frame_index]
        .variable_count
}

/// The slots of the block's frame that a function may write through
/// `$GLOBALS`: all variables when it finds them by name.
fn list_outside_slots(bytecode_program: &BytecodeProgram, block_index: usize) -> Vec<u32> {
    let frame_index = bytecode_program.block_items[block_index].frame_index;
    if bytecode_program.frame_items[frame_index]
        .function_index
        .is_some()
    {
        return Vec::new();
    }
    match &bytecode_program.outside_slot_items {
        Some(outside_slots) => outside_slots.clone(),
        None => (0..find_variable_count(bytecode_program, block_index)).collect(),
    }
}

/// The slots an instruction writes in the frame it runs in, and whether it
/// may write any of the frame's variables beside them, found by name.
/// `None` for one that runs code that arrives.
fn list_block_writes(
    bytecode_program: &BytecodeProgram,
    code_instruction: CodeInstruction,
) -> Option<(Vec<u32>, bool)> {
    let is_found = |slot_index: &u32| *slot_index != NO_RESULT_SLOT;
    Some(match code_instruction {
        CodeInstruction::ReadByName {
            target_slot,
            is_taken: true,
            ..
        }
        | CodeInstruction::UseScope {
            target_slot,
            scope_use: ScopeUse::ExtractArray,
            ..
        }
        | CodeInstruction::AskParameter { target_slot, .. } => (vec![target_slot], true),
        CodeInstruction::WriteByName { .. } | CodeInstruction::UnsetByName { .. } => {
            (Vec::new(), true)
        }
        CodeInstruction::LinkByName {
            linked_slot,
            checked_slot,
            ..
        } => (
            [linked_slot, checked_slot]
                .into_iter()
                .filter(is_found)
                .collect(),
            true,
        ),
        CodeInstruction::DeclareFunction { .. } => (Vec::new(), false),
        CodeInstruction::StartSharedWalk {
            list_slot,
            walked_slot,
        } => (vec![list_slot, list_slot + 1, walked_slot], true),
        CodeInstruction::WalkShared {
            list_slot,
            walked_slot,
            value_slot,
            key_slot,
            ..
        } => (
            [list_slot, list_slot + 1, walked_slot, value_slot, key_slot]
                .into_iter()
                .filter(is_found)
                .collect(),
            true,
        ),
        CodeInstruction::EndSharedWalk { list_slot } => (vec![list_slot, list_slot + 1], true),
        _ => (
            list_written_slots(bytecode_program, code_instruction)?,
            false,
        ),
    })
}

/// Whether an instruction surely runs no function, for what its operands
/// hold: it calls none, and gives no warning, which the script's error
/// handler would take. What ends the script may be neither.
fn is_quiet_instruction(
    code_instruction: CodeInstruction,
    read_fact: &dyn Fn(ValueOperand) -> SlotFact,
) -> bool {
    let is_number = |value_operand| read_fact(value_operand).is_number();
    let is_set = |value_operand| {
        !read_fact(value_operand)
            .type_set
            .may_be(SlotKinds::UNSET_SLOT)
    };
    // PHP warns of a NAN used as a condition.
    let is_plain_condition = |value_operand| {
        is_set(value_operand)
            && !read_fact(value_operand)
                .type_set
                .may_be(SlotKinds::FLOAT_NUMBER)
    };
    match code_instruction {
        CodeInstruction::JumpTo { .. }
        | CodeInstruction::PathKey { .. }
        | CodeInstruction::PrintText { .. }
        | CodeInstruction::RandomInto { .. }
        | CodeInstruction::JumpIfPresent { .. }
        | CodeInstruction::StartArray { .. }
        | CodeInstruction::MoveValue { .. }
        | CodeInstruction::UnsetSlot { .. } => true,
        CodeInstruction::CopyValue { source_operand, .. } => is_set(source_operand),
        CodeInstruction::EchoValue { echo_operand } => is_number(echo_operand),
        CodeInstruction::ArithmeticValue {
            arithmetic_operator,
            left_operand,
            right_operand,
            ..
        } => match arithmetic_operator {
            ArithmeticOperator::AddOperator
            | ArithmeticOperator::SubtractOperator
            | ArithmeticOperator::MultiplyOperator
            | ArithmeticOperator::DivideOperator
            | ArithmeticOperator::OrderOperator => {
                is_number(left_operand) && is_number(right_operand)
            }
            // PHP warns of a power of 0 below 0.
            ArithmeticOperator::PowerOperator => false,
            _ => read_fact(left_operand).is_whole() && read_fact(right_operand).is_whole(),
        },
        CodeInstruction::CompareValues {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JumpIfLess {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JumpIfCompare {
            left_operand,
            right_operand,
            ..
        } => is_number(left_operand) && is_number(right_operand),
        CodeInstruction::JumpIfValue {
            condition_operand, ..
        } => is_plain_condition(condition_operand),
        CodeInstruction::NotValue { source_operand, .. } => is_plain_condition(source_operand),
        CodeInstruction::CastValue {
            cast_kind,
            source_operand,
            ..
        } => {
            let type_set = read_fact(source_operand).type_set;
            type_set.is_only(SlotKinds::WHOLE_NUMBER.join_set(SlotKinds::BOOLEAN_VALUE))
                || (cast_kind.is_type_test() && is_set(source_operand))
        }
        CodeInstruction::StepSlot { variable_slot, .. }
        | CodeInstruction::StepInto { variable_slot, .. } => {
            is_number(ValueOperand::SlotValue(variable_slot))
        }
        _ => false,
    }
}

/// What each slot of the block's frame can hold, from every instruction of
/// the frame's blocks: the types each gives, for the types its operands
/// can have, until nothing is added. Empty when one runs code that
/// arrives.
fn find_slot_sets(
    bytecode_program: &BytecodeProgram,
    (block_index, parameter_count): (usize, u32),
    callee_rules: &CalleeRules,
) -> Vec<SlotKinds> {
    let frame_index = bytecode_program.block_items[block_index].frame_index;
    let frame_layout = &bytecode_program.frame_items[frame_index];
    let slot_count = frame_layout.slot_count as usize;
    // A function's parameters have the values its calls give, and the
    // slots after the temporary ones are nphp's own.
    let own_start = [
        frame_layout.name_store_slot,
        frame_layout.argument_list_slot,
    ]
    .into_iter()
    .flatten()
    .min()
    .unwrap_or(u32::MAX);
    let mut slot_facts: Vec<SlotFact> = (0..frame_layout.slot_count)
        .map(|slot_index| {
            SlotFact::create_fact(if slot_index < parameter_count || slot_index >= own_start {
                SlotKinds::ANY_TYPE
            } else if slot_index < frame_layout.variable_count {
                SlotKinds::UNSET_SLOT
            } else {
                SlotKinds::UNWRITTEN_SLOT
            })
        })
        .collect();
    for slot_index in list_outside_slots(bytecode_program, block_index) {
        if let Some(slot_fact) = slot_facts.get_mut(slot_index as usize) {
            slot_fact.type_set = SlotKinds::ANY_TYPE;
        }
    }
    let mut written_items: Vec<(usize, usize, Vec<u32>)> = Vec::new();
    for (other_index, code_block) in bytecode_program.block_items.iter().enumerate() {
        if code_block.frame_index != frame_index {
            continue;
        }
        for (instruction_index, &code_instruction) in
            code_block.instruction_items.iter().enumerate()
        {
            let Some((written_slots, is_any_variable)) =
                list_block_writes(bytecode_program, code_instruction)
            else {
                return Vec::new();
            };
            if is_any_variable {
                forget_slots(0..frame_layout.variable_count, &mut slot_facts);
            }
            if let Some((moved_slot, left_set)) = find_moved_slot(code_instruction) {
                let type_set = &mut slot_facts[moved_slot as usize].type_set;
                *type_set = type_set.join_set(left_set);
            }
            if !written_slots.is_empty() {
                written_items.push((other_index, instruction_index, written_slots));
            }
        }
    }
    let callee_items: Vec<Option<i64>> = written_items
        .iter()
        .map(|&(other_index, instruction_index, _)| {
            callee_rules.find_number(
                &bytecode_program.block_items[other_index].instruction_items,
                instruction_index,
            )
        })
        .collect();
    loop {
        let mut is_changed = false;
        for ((other_index, instruction_index, written_slots), &own_callee) in
            written_items.iter().zip(&callee_items)
        {
            let code_instruction =
                bytecode_program.block_items[*other_index].instruction_items[*instruction_index];
            let given_fact = find_given_fact(
                code_instruction,
                &|value_operand| read_operand(bytecode_program, &slot_facts, value_operand),
                &|argument_slot| slot_facts.get(argument_slot as usize).copied(),
                own_callee,
                callee_rules,
            );
            for &slot_index in written_slots {
                let Some(slot_fact) = slot_facts.get_mut(slot_index as usize) else {
                    continue;
                };
                let written_set = match given_fact {
                    Some(given_fact) if find_target_slot(code_instruction) == Some(slot_index) => {
                        given_fact.type_set
                    }
                    Some(_) if matches!(code_instruction, CodeInstruction::CallFound { .. }) => {
                        continue;
                    }
                    // The variable of `$target = $name++`.
                    Some(given_fact)
                        if matches!(code_instruction, CodeInstruction::StepInto { .. }) =>
                    {
                        given_fact.type_set.join_set(SlotKinds::ANY_NUMBER)
                    }
                    _ => SlotKinds::ANY_TYPE,
                };
                let joined_set = slot_fact.type_set.join_set(written_set);
                is_changed |= joined_set != slot_fact.type_set;
                slot_fact.type_set = joined_set;
            }
        }
        if !is_changed {
            break;
        }
    }
    debug_assert_eq!(slot_facts.len(), slot_count);
    slot_facts
        .into_iter()
        .map(|slot_fact| slot_fact.type_set)
        .collect()
}

/// What an operand holds, from what the slots hold.
fn read_operand(
    bytecode_program: &BytecodeProgram,
    slot_facts: &[SlotFact],
    value_operand: ValueOperand,
) -> SlotFact {
    match value_operand {
        ValueOperand::ConstantValue(constant_value) => {
            SlotFact::create_range(constant_value, constant_value)
        }
        ValueOperand::ConstantItem(constant_index) => {
            match bytecode_program.constant_items.get(constant_index as usize) {
                Some(&ScriptConstant::IntegerNumber(integer_value)) => {
                    SlotFact::create_range(integer_value, integer_value)
                }
                Some(&ScriptConstant::FloatNumber(float_value)) => {
                    SlotFact::create_float(float_value)
                }
                Some(ScriptConstant::BooleanValue(_)) => {
                    SlotFact::create_fact(SlotKinds::BOOLEAN_VALUE)
                }
                Some(ScriptConstant::TextBytes(_) | ScriptConstant::ArrayItems(_)) => {
                    SlotFact::create_fact(SlotKinds::COUNTED_VALUE)
                }
                _ => SlotFact::ANY_VALUE,
            }
        }
        ValueOperand::SlotValue(slot_index) => slot_facts
            .get(slot_index as usize)
            .copied()
            .unwrap_or(SlotFact::ANY_VALUE),
    }
}

/// What an instruction puts in its target ([`find_target_slot`]); `None`
/// when nothing is known of it.
fn find_given_fact(
    code_instruction: CodeInstruction,
    read_fact: &dyn Fn(ValueOperand) -> SlotFact,
    read_slot: &dyn Fn(u32) -> Option<SlotFact>,
    own_callee: Option<i64>,
    callee_rules: &CalleeRules,
) -> Option<SlotFact> {
    Some(match code_instruction {
        CodeInstruction::CopyValue { source_operand, .. } => read_fact(source_operand),
        CodeInstruction::ArithmeticValue {
            arithmetic_operator,
            left_operand,
            right_operand,
            ..
        } => find_arithmetic_fact(
            arithmetic_operator,
            read_fact(left_operand),
            read_fact(right_operand),
        ),
        CodeInstruction::CompareValues { .. }
        | CodeInstruction::NotValue { .. }
        | CodeInstruction::CheckFunction { .. }
        | CodeInstruction::CastValue {
            cast_kind: CastKind::BooleanValue,
            ..
        } => SlotFact::create_fact(SlotKinds::BOOLEAN_VALUE),
        CodeInstruction::CastValue { cast_kind, .. } if cast_kind.is_type_test() => {
            SlotFact::create_fact(SlotKinds::BOOLEAN_VALUE)
        }
        CodeInstruction::CastValue {
            cast_kind,
            source_operand,
            ..
        } => {
            let source_fact = read_fact(source_operand);
            match cast_kind {
                CastKind::IntegerNumber if source_fact.is_whole() => source_fact,
                CastKind::IntegerNumber | CastKind::TypeNumber => {
                    SlotFact::create_fact(SlotKinds::WHOLE_NUMBER)
                }
                CastKind::FloatNumber => SlotFact::create_fact(SlotKinds::FLOAT_NUMBER),
                _ => SlotFact::create_fact(SlotKinds::COUNTED_VALUE),
            }
        }
        CodeInstruction::RandomInto {
            minimum_operand,
            maximum_operand,
            ..
        } => {
            let (minimum_fact, maximum_fact) =
                (read_fact(minimum_operand), read_fact(maximum_operand));
            if minimum_fact.is_whole() && maximum_fact.is_whole() {
                minimum_fact.cover_both(maximum_fact)
            } else {
                SlotFact::create_fact(SlotKinds::WHOLE_NUMBER)
            }
        }
        CodeInstruction::StepSlot {
            variable_slot,
            step_direction,
        } => find_step_fact(read_slot(variable_slot)?, step_direction),
        CodeInstruction::StepInto { variable_slot, .. } => {
            read_fact(ValueOperand::SlotValue(variable_slot))
        }
        CodeInstruction::MoveValue { source_slot, .. } => {
            read_fact(ValueOperand::SlotValue(source_slot))
        }
        CodeInstruction::CountItems { .. } => SlotFact::create_range(0, i64::MAX),
        CodeInstruction::JoinParts { .. }
        | CodeInstruction::JoinValues { .. }
        | CodeInstruction::StartArray { .. }
        | CodeInstruction::AddElement { .. }
        | CodeInstruction::SetPlace { .. }
        | CodeInstruction::LoadPlacePath { .. } => SlotFact::create_fact(SlotKinds::COUNTED_VALUE),
        // A small list may stay there, with no value in it.
        CodeInstruction::UnsetSlot {
            keeps_room: true, ..
        } => SlotFact::create_fact(SlotKinds::UNSET_SLOT.join_set(SlotKinds::COUNTED_VALUE)),
        CodeInstruction::UnsetSlot { .. } => SlotFact::create_fact(SlotKinds::UNSET_SLOT),
        CodeInstruction::SilenceStart { .. } => SlotFact::create_fact(SlotKinds::WHOLE_NUMBER),
        CodeInstruction::CallExtension { function_index, .. }
        | CodeInstruction::CallExtensionSlots { function_index, .. } => {
            let returned_types = find_entry(function_index).find_returned_types();
            SlotFact::create_fact(convert_types(returned_types))
        }
        CodeInstruction::CallArray { function_place, .. } => SlotFact::create_fact(convert_types(
            find_array_types(FIRST_ARRAY_FUNCTION - i64::from(function_place)),
        )),
        CodeInstruction::CallFound {
            argument_slot,
            argument_count,
            ..
        } => {
            let own_number = own_callee?;
            if (callee_rules.gives_float)(own_number) {
                return Some(SlotFact::create_fact(SlotKinds::FLOAT_NUMBER));
            }
            let read_argument = |argument_index: u32| read_slot(argument_slot + argument_index);
            match (own_number, argument_count) {
                (IS_NAN_FUNCTION | IS_INFINITE_FUNCTION | IS_FINITE_FUNCTION, _) => {
                    SlotFact::create_fact(SlotKinds::BOOLEAN_VALUE)
                }
                (ABSOLUTE_FUNCTION, 1) => {
                    let argument_fact = read_argument(0)?;
                    if argument_fact.is_whole() && argument_fact.low_value > i64::MIN {
                        let (low_value, high_value) =
                            (argument_fact.low_value, argument_fact.high_value);
                        SlotFact::create_range(
                            low_value.max(-high_value).max(0),
                            high_value.max(-low_value),
                        )
                    } else if argument_fact.is_float() {
                        SlotFact::create_fact(SlotKinds::FLOAT_NUMBER)
                    } else {
                        SlotFact::create_fact(SlotKinds::ANY_NUMBER)
                    }
                }
                (DIVIDE_WHOLE_FUNCTION, 2) => {
                    let left_fact = read_argument(0)?;
                    if left_fact.is_whole() && left_fact.low_value > i64::MIN {
                        let largest_size = left_fact.high_value.max(-left_fact.low_value).max(0);
                        SlotFact::create_range(-largest_size, largest_size)
                    } else {
                        SlotFact::create_fact(SlotKinds::WHOLE_NUMBER)
                    }
                }
                (MERSENNE_RAND_FUNCTION, 2) => {
                    let (first_fact, second_fact) = (read_argument(0)?, read_argument(1)?);
                    if first_fact.is_whole() && second_fact.is_whole() {
                        first_fact.cover_both(second_fact)
                    } else {
                        SlotFact::create_fact(SlotKinds::WHOLE_NUMBER)
                    }
                }
                (LEAST_PAIR_FUNCTION | GREATEST_PAIR_FUNCTION, 2) => {
                    let (first_fact, second_fact) = (read_argument(0)?, read_argument(1)?);
                    if first_fact.is_number() && second_fact.is_number() {
                        first_fact.cover_both(second_fact)
                    } else {
                        SlotFact::create_fact(first_fact.type_set.join_set(second_fact.type_set))
                    }
                }
                (
                    RAISE_FUNCTION | READ_BINARY_FUNCTION | READ_HEX_FUNCTION | READ_OCTAL_FUNCTION,
                    _,
                ) => SlotFact::create_fact(SlotKinds::ANY_NUMBER),
                (
                    WRITE_BINARY_FUNCTION
                    | WRITE_HEX_FUNCTION
                    | WRITE_OCTAL_FUNCTION
                    | CONVERT_BASE_FUNCTION,
                    _,
                ) => SlotFact::create_fact(SlotKinds::COUNTED_VALUE),
                _ => return None,
            }
        }
        _ => return None,
    })
}

/// The kinds a value of these types may be of.
fn convert_types(value_types: TypeSet) -> SlotKinds {
    [
        (TypeSet::NULL_TYPE, SlotKinds::UNSET_SLOT),
        (TypeSet::BOOLEAN_TYPE, SlotKinds::BOOLEAN_VALUE),
        (TypeSet::INTEGER_TYPE, SlotKinds::WHOLE_NUMBER),
        (TypeSet::FLOAT_TYPE, SlotKinds::FLOAT_NUMBER),
        (TypeSet::TEXT_TYPE, SlotKinds::COUNTED_VALUE),
        (TypeSet::ARRAY_TYPE, SlotKinds::COUNTED_VALUE),
    ]
    .into_iter()
    .filter(|&(type_set, _)| !value_types.find_shared_types(type_set).is_empty_set())
    .fold(SlotKinds::NO_KIND, |joined_set, (_, slot_set)| {
        joined_set.join_set(slot_set)
    })
}

/// What `left <operator> right` gives, when it doesn't stop the script.
fn find_arithmetic_fact(
    arithmetic_operator: ArithmeticOperator,
    left_fact: SlotFact,
    right_fact: SlotFact,
) -> SlotFact {
    let is_whole_pair = left_fact.is_whole() && right_fact.is_whole();
    let [low_left, high_left, low_right, high_right] = [
        left_fact.low_value,
        left_fact.high_value,
        right_fact.low_value,
        right_fact.high_value,
    ]
    .map(i128::from);
    match arithmetic_operator {
        ArithmeticOperator::AddOperator if is_whole_pair => {
            SlotFact::create_wide(low_left + low_right, high_left + high_right)
        }
        ArithmeticOperator::SubtractOperator if is_whole_pair => {
            SlotFact::create_wide(low_left - high_right, high_left - low_right)
        }
        ArithmeticOperator::MultiplyOperator if is_whole_pair => {
            let product_items = [
                low_left * low_right,
                low_left * high_right,
                high_left * low_right,
                high_left * high_right,
            ];
            SlotFact::create_wide(
                product_items.into_iter().min().unwrap_or(i128::MIN),
                product_items.into_iter().max().unwrap_or(i128::MAX),
            )
        }
        ArithmeticOperator::AddOperator
        | ArithmeticOperator::SubtractOperator
        | ArithmeticOperator::MultiplyOperator
        | ArithmeticOperator::DivideOperator
        | ArithmeticOperator::PowerOperator => {
            // Two arrays added give an array.
            let may_be_array = arithmetic_operator == ArithmeticOperator::AddOperator
                && left_fact.type_set.may_be(SlotKinds::COUNTED_VALUE)
                && right_fact.type_set.may_be(SlotKinds::COUNTED_VALUE);
            // A float on either side gives one.
            SlotFact::create_fact(if may_be_array {
                SlotKinds::ANY_NUMBER.join_set(SlotKinds::COUNTED_VALUE)
            } else if left_fact.is_float() || right_fact.is_float() {
                SlotKinds::FLOAT_NUMBER
            } else {
                SlotKinds::ANY_NUMBER
            })
        }
        ArithmeticOperator::ModuloOperator => {
            // The sign of the left side, and nearer to 0 than the right.
            let largest_size = low_right.abs().max(high_right.abs()) - 1;
            if is_whole_pair && largest_size >= 0 {
                SlotFact::create_wide(
                    if low_left >= 0 {
                        0
                    } else {
                        (-largest_size).max(low_left)
                    },
                    if high_left <= 0 {
                        0
                    } else {
                        largest_size.min(high_left)
                    },
                )
            } else {
                SlotFact::create_fact(SlotKinds::WHOLE_NUMBER)
            }
        }
        ArithmeticOperator::ShiftLeftOperator | ArithmeticOperator::ShiftRightOperator => {
            SlotFact::create_fact(SlotKinds::WHOLE_NUMBER)
        }
        ArithmeticOperator::OrderOperator => SlotFact::create_range(-1, 1),
        ArithmeticOperator::LogicXorOperator => {
            SlotFact::create_fact(SlotKinds::BOOLEAN_VALUE.join_set(SlotKinds::WHOLE_NUMBER))
        }
        // Of two strings, byte by byte.
        ArithmeticOperator::BitAndOperator
        | ArithmeticOperator::BitOrOperator
        | ArithmeticOperator::BitXorOperator
        | ArithmeticOperator::BitNotOperator => {
            let may_be_text = left_fact.type_set.may_be(SlotKinds::COUNTED_VALUE)
                && (arithmetic_operator == ArithmeticOperator::BitNotOperator
                    || right_fact.type_set.may_be(SlotKinds::COUNTED_VALUE));
            SlotFact::create_fact(if may_be_text {
                SlotKinds::WHOLE_NUMBER.join_set(SlotKinds::COUNTED_VALUE)
            } else {
                SlotKinds::WHOLE_NUMBER
            })
        }
    }
}

/// What a variable holds after `++` or `--`: a string may become another.
fn find_step_fact(
    variable_fact: SlotFact,
    step_direction: crate::value_rules::StepDirection,
) -> SlotFact {
    if variable_fact.is_whole() {
        let step_amount = match step_direction {
            crate::value_rules::StepDirection::StepUp => 1,
            crate::value_rules::StepDirection::StepDown => -1,
        };
        return SlotFact::create_wide(
            i128::from(variable_fact.low_value) + step_amount,
            i128::from(variable_fact.high_value) + step_amount,
        );
    }
    if variable_fact.is_float() {
        return SlotFact::create_fact(SlotKinds::FLOAT_NUMBER);
    }
    // `--` leaves `null`.
    SlotFact::create_fact(variable_fact.type_set.join_set(SlotKinds::ANY_NUMBER))
}

/// Whether `left / right` of two whole numbers is the same number as the
/// division of both as floats: each is a float exactly, so a quotient
/// that comes out even does too.
pub fn divides_as_float(left_fact: SlotFact, right_fact: SlotFact) -> bool {
    const EXACT_LIMIT: i64 = 1 << 53;
    left_fact.is_within(-EXACT_LIMIT, EXACT_LIMIT)
        && right_fact.is_within(-EXACT_LIMIT, EXACT_LIMIT)
        && (right_fact.low_value > 0 || right_fact.high_value < 0)
        // -0.0 has a sign that 0 has not.
        && (right_fact.low_value > 0 || left_fact.low_value > 0 || left_fact.high_value < 0)
}

/// The slot an instruction puts the value it gives in, for certain.
fn find_target_slot(code_instruction: CodeInstruction) -> Option<u32> {
    match code_instruction {
        CodeInstruction::CopyValue { target_slot, .. }
        | CodeInstruction::ArithmeticValue { target_slot, .. }
        | CodeInstruction::ReadOffset { target_slot, .. }
        | CodeInstruction::ReadPath { target_slot, .. }
        | CodeInstruction::StartArray { target_slot, .. }
        | CodeInstruction::AddElement { target_slot, .. }
        | CodeInstruction::SetPlace { target_slot, .. }
        | CodeInstruction::MoveValue { target_slot, .. }
        | CodeInstruction::CountItems { target_slot, .. }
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
        | CodeInstruction::UseScope { target_slot, .. }
        | CodeInstruction::CheckType { target_slot, .. }
        | CodeInstruction::ListArguments { target_slot, .. }
        | CodeInstruction::FindFunction { target_slot, .. }
        | CodeInstruction::CheckFunction { target_slot, .. }
        | CodeInstruction::UseClosure { target_slot, .. }
        | CodeInstruction::CountArguments { target_slot, .. }
        | CodeInstruction::ReadArgument { target_slot, .. }
        | CodeInstruction::StepInto { target_slot, .. }
        | CodeInstruction::IncludeFile { target_slot, .. }
        | CodeInstruction::IncludePath { target_slot, .. }
        | CodeInstruction::EvalCode { target_slot, .. }
        | CodeInstruction::CallFound { target_slot, .. }
        | CodeInstruction::CallExtension { target_slot, .. }
        | CodeInstruction::CallArray { target_slot, .. }
        | CodeInstruction::CallExtensionSlots { target_slot, .. }
        | CodeInstruction::SilenceStart {
            saved_slot: target_slot,
        } => Some(target_slot),
        CodeInstruction::ChangeArray { target_slot, .. } => {
            (target_slot != NO_RESULT_SLOT).then_some(target_slot)
        }
        CodeInstruction::UnsetSlot { variable_slot, .. }
        | CodeInstruction::StepSlot { variable_slot, .. } => Some(variable_slot),
        _ => None,
    }
}

/// The slot a value is moved out of ([`CodeInstruction::MoveValue`]), and
/// what that leaves there. A store in an array may leave the string that
/// changed places with the value, which is let go of later.
fn find_moved_slot(code_instruction: CodeInstruction) -> Option<(u32, SlotKinds)> {
    let (moved_operand, left_set) = match code_instruction {
        CodeInstruction::MoveValue { source_slot, .. } => {
            (ValueOperand::SlotValue(source_slot), SlotKinds::UNSET_SLOT)
        }
        CodeInstruction::CheckType {
            source_operand,
            is_moved: true,
            ..
        } => (source_operand, SlotKinds::UNSET_SLOT),
        // A number stays there, and nothing reads it again; a string or
        // an array is let go of.
        CodeInstruction::CountItems {
            source_operand,
            is_moved: true,
            ..
        }
        | CodeInstruction::PassArgument {
            argument_operand: source_operand,
            is_moved: true,
            ..
        } => (source_operand, SlotKinds::UNWRITTEN_SLOT),
        CodeInstruction::AddElement {
            source_operand,
            is_moved: true,
            ..
        }
        | CodeInstruction::SetPlace {
            source_operand,
            is_moved: true,
            ..
        } => (source_operand, SlotKinds::ANY_TYPE),
        CodeInstruction::ChangePath {
            stored_operand,
            is_moved: true,
            ..
        }
        | CodeInstruction::WriteOffset {
            stored_operand,
            is_moved: true,
            ..
        } => (stored_operand.find_operand(), SlotKinds::ANY_TYPE),
        _ => return None,
    };
    match moved_operand {
        ValueOperand::SlotValue(slot_index) => Some((slot_index, left_set)),
        _ => None,
    }
}

/// The slots whose facts are kept for an instruction.
fn list_touched_slots(
    bytecode_program: &BytecodeProgram,
    code_instruction: CodeInstruction,
) -> Vec<u32> {
    let mut touched_slots: Vec<u32> = list_read_slots(bytecode_program, code_instruction)
        .into_iter()
        .chain(find_target_slot(code_instruction))
        .collect();
    touched_slots.sort_unstable();
    touched_slots.dedup();
    touched_slots
}

fn reads_slot(
    bytecode_program: &BytecodeProgram,
    code_instruction: CodeInstruction,
    slot_index: u32,
) -> bool {
    list_read_slots(bytecode_program, code_instruction).contains(&slot_index)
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
            | CodeInstruction::StopName { .. }
            | CodeInstruction::StopMissing { .. }
    )
}
