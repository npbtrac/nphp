//! Short bodies done directly on their variables, with no interpreter of
//! their own: functions code from `eval` declared, and the code of an
//! `eval` itself. Making an interpreter and clearing it away takes longer
//! than such a body runs. Three kinds are known: steps on whole numbers,
//! `return $list[$key];` of a function that gives a reference, and code
//! that is one call of a function.
//!
//! Anything a body can't do this way (another type, a number too large, a
//! warning, an error) is found before anything has changed: the body then
//! runs in an interpreter, as any other does.

use super::*;
use crate::array_items::ItemValue;
use crate::reference_blocks::{AskedUse, SpreadSharing};
use crate::script_bytecode::AskedPlace;
use crate::value_rules::find_text_key;

/// How many slots a body has at most.
const MAX_QUICK_SLOTS: u32 = 32;

/// How many variables outside the body it uses at most.
const MAX_QUICK_PLACES: usize = 8;

/// How many values a call has at most.
const MAX_QUICK_ARGUMENTS: usize = 8;

/// How a function's body can run.
#[derive(Clone, Copy)]
pub(super) enum QuickBody {
    /// Only in an interpreter.
    NotQuick,
    /// Steps on whole numbers, with no loop.
    NumberSteps,
    /// `return $list[$key];`, a reference to the element.
    GivenElement(ElementParts),
}

/// How the code of an `eval` can run.
pub(super) enum QuickCode {
    NotQuick,
    NumberSteps,
    OneCall(Box<QuickCall>),
}

/// Code that is one call of a function, with variables and written values.
/// It has the places of the steps, not what is in them: pieces of code
/// that are the same but for their numbers share it.
pub(super) struct QuickCall {
    /// The index of the call's step.
    call_index: u32,
    argument_items: Box<[QuickArgument]>,
    /// The variable that gets the value.
    stored_slot: Option<u32>,
    is_returned: bool,
    /// The function, once a run in an interpreter found it.
    found_callee: core::cell::OnceCell<QuickCallee>,
}

struct QuickArgument {
    /// The index of the step that reads it.
    step_index: u32,
    /// Whether it is given by reference to a function that takes it so;
    /// one that isn't is an error there.
    can_share: bool,
    /// Whether the function is asked at all.
    is_asked: bool,
}

struct QuickCallee {
    lower_name: Rc<[u8]>,
    /// Its place among those of code from `eval`; `None` for the host's.
    eval_place: Option<u32>,
    /// A bit for each value it takes by reference.
    shared_bits: u32,
    /// Whether the call can be made this way.
    is_quick: bool,
}

/// Where the value of a body's variable is.
pub(crate) enum SlotPlace {
    /// A whole number, there: it gets what the body leaves.
    NumberAt(*mut i64),
    /// This whole number, a copy the body has for itself.
    OwnNumber(i64),
    /// Nowhere: the variable is the body's own, and has no value yet.
    OwnSlot,
    /// The body can't use it this way.
    NotNumber,
}

/// The values outside a body that it works on, by the slots of its
/// variables.
pub(crate) trait QuickValues {
    fn find_place(&mut self, slot_index: u32) -> SlotPlace;
    /// The value of the reference in a slot, when it has one.
    fn find_shared_item(&mut self, slot_index: u32) -> Option<*mut ItemValue>;
    fn view_plain_value(&self, slot_index: u32) -> Option<ValueView<'_>>;
}

/// Where the whole number of a reference's value, or of an array's
/// element, is.
#[inline(always)]
pub(crate) fn find_item_number(item_value: &mut ItemValue) -> SlotPlace {
    #[cfg(nphp_runtime)]
    if item_value.view_integer().is_some() {
        // A whole number is the cell's first 8 bytes.
        return SlotPlace::NumberAt(item_value.find_cell_mut().cast());
    }
    #[cfg(not(nphp_runtime))]
    if let ScriptValue::IntegerNumber(whole_number) = item_value {
        return SlotPlace::NumberAt(whole_number);
    }
    SlotPlace::NotNumber
}

/// The same for a slot of an interpreter.
#[inline(always)]
pub(super) fn find_slot_number(slot_cell: &mut ScriptValue) -> SlotPlace {
    match slot_cell {
        ScriptValue::IntegerNumber(whole_number) => SlotPlace::NumberAt(whole_number),
        ScriptValue::SharedValue(shared_value) => {
            // Safety: nothing else looks at the reference's value while
            // the number's place is worked out.
            find_item_number(unsafe { &mut *shared_value.find_value_mut() })
        }
        _ => SlotPlace::NotNumber,
    }
}

/// The values of a call.
impl QuickValues for Vec<ScriptValue> {
    fn find_place(&mut self, slot_index: u32) -> SlotPlace {
        match self.get_mut(slot_index as usize) {
            Some(ScriptValue::IntegerNumber(own_number)) => SlotPlace::OwnNumber(*own_number),
            Some(argument_value) => find_slot_number(argument_value),
            None => SlotPlace::OwnSlot,
        }
    }

    fn find_shared_item(&mut self, slot_index: u32) -> Option<*mut ItemValue> {
        match self.get(slot_index as usize)? {
            // Safety: only an address is taken.
            ScriptValue::SharedValue(shared_value) => {
                Some(unsafe { shared_value.find_value_mut() })
            }
            _ => None,
        }
    }

    fn view_plain_value(&self, slot_index: u32) -> Option<ValueView<'_>> {
        view_value(self.get(slot_index as usize)?)
    }
}

/// The variables of the scope that runs an `eval`.
struct ScopeValues<'host> {
    eval_host: &'host mut dyn EvalHost,
    /// How many variables the scope has; those after are the code's own,
    /// which get their names when it ends.
    scope_count: u32,
}

impl QuickValues for ScopeValues<'_> {
    fn find_place(&mut self, slot_index: u32) -> SlotPlace {
        if slot_index < self.scope_count {
            self.eval_host.find_scope_number(slot_index)
        } else {
            SlotPlace::NotNumber
        }
    }

    fn find_shared_item(&mut self, _slot_index: u32) -> Option<*mut ItemValue> {
        None
    }

    fn view_plain_value(&self, _slot_index: u32) -> Option<ValueView<'_>> {
        None
    }
}

/// The whole numbers of a body while it runs. Its variables get theirs
/// when it ends: until then nothing outside has changed.
struct NumberSlots<'run> {
    quick_values: &'run mut dyn QuickValues,
    variable_count: u32,
    slot_numbers: [i64; MAX_QUICK_SLOTS as usize],
    /// A bit for each slot with a number, and for each that got one here.
    known_bits: u32,
    changed_bits: u32,
    place_items: [(u32, *mut i64); MAX_QUICK_PLACES],
    place_count: usize,
}

impl NumberSlots<'_> {
    /// Reads a variable from outside, if it has a value there. `None` when
    /// it is no whole number, or another variable has the same reference:
    /// each would have to see what the other gets.
    fn open_variable(&mut self, slot_index: u32) -> Option<()> {
        match self.quick_values.find_place(slot_index) {
            SlotPlace::NumberAt(number_place) => {
                let is_known = self.place_items[..self.place_count]
                    .iter()
                    .any(|&(_, known_place)| known_place == number_place);
                if is_known || self.place_count == MAX_QUICK_PLACES {
                    return None;
                }
                self.place_items[self.place_count] = (slot_index, number_place);
                self.place_count += 1;
                // Safety: the place is a live whole number, which nothing
                // else changes while the body runs.
                self.slot_numbers[slot_index as usize] = unsafe { *number_place };
                self.known_bits |= 1 << slot_index;
                Some(())
            }
            SlotPlace::OwnNumber(own_number) => {
                self.slot_numbers[slot_index as usize] = own_number;
                self.known_bits |= 1 << slot_index;
                Some(())
            }
            SlotPlace::OwnSlot => Some(()),
            SlotPlace::NotNumber => None,
        }
    }

    #[inline(always)]
    fn read_slot(&mut self, slot_index: u32) -> Option<i64> {
        if self.known_bits >> slot_index & 1 == 0 {
            if slot_index >= self.variable_count {
                return None;
            }
            self.open_variable(slot_index)?;
            if self.known_bits >> slot_index & 1 == 0 {
                return None;
            }
        }
        Some(self.slot_numbers[slot_index as usize])
    }

    #[inline(always)]
    fn read_operand(&mut self, value_operand: ValueOperand) -> Option<i64> {
        match value_operand {
            ValueOperand::ConstantValue(whole_number) => Some(whole_number),
            ValueOperand::SlotValue(slot_index) => self.read_slot(slot_index),
            ValueOperand::ConstantItem(_) => None,
        }
    }

    #[inline(always)]
    fn write_slot(&mut self, slot_index: u32, new_number: i64) -> Option<()> {
        let slot_bit = 1 << slot_index;
        if self.known_bits & slot_bit == 0 && slot_index < self.variable_count {
            self.open_variable(slot_index)?;
        }
        self.slot_numbers[slot_index as usize] = new_number;
        self.known_bits |= slot_bit;
        self.changed_bits |= slot_bit;
        Some(())
    }

    /// Runs the steps, and gives what they return.
    fn run_steps(
        &mut self,
        instruction_items: &[CodeInstruction],
        constant_values: &[ScriptValue],
    ) -> Option<ScriptValue> {
        let mut next_index = 0;
        while let Some(&code_instruction) = instruction_items.get(next_index) {
            next_index += 1;
            match code_instruction {
                CodeInstruction::CopyValue {
                    target_slot,
                    source_operand,
                }
                | CodeInstruction::WriteShared {
                    variable_slot: target_slot,
                    source_operand,
                } => {
                    let source_number = self.read_operand(source_operand)?;
                    self.write_slot(target_slot, source_number)?;
                }
                CodeInstruction::ReadShared {
                    target_slot,
                    variable_slot,
                    ..
                } => {
                    let source_number = self.read_slot(variable_slot)?;
                    self.write_slot(target_slot, source_number)?;
                }
                CodeInstruction::CheckType {
                    target_slot,
                    source_operand,
                    type_set,
                    ..
                } => {
                    if !type_set.has_types(TypeSet::INTEGER_TYPE) {
                        return None;
                    }
                    let source_number = self.read_operand(source_operand)?;
                    self.write_slot(target_slot, source_number)?;
                }
                CodeInstruction::ArithmeticValue {
                    arithmetic_operator,
                    target_slot,
                    left_operand,
                    right_operand,
                } => {
                    let left_number = self.read_operand(left_operand)?;
                    let right_number = self.read_operand(right_operand)?;
                    let new_number = match arithmetic_operator {
                        ArithmeticOperator::AddOperator => left_number.checked_add(right_number)?,
                        ArithmeticOperator::SubtractOperator => {
                            left_number.checked_sub(right_number)?
                        }
                        ArithmeticOperator::MultiplyOperator => {
                            left_number.checked_mul(right_number)?
                        }
                        _ => return None,
                    };
                    self.write_slot(target_slot, new_number)?;
                }
                CodeInstruction::StepSlot {
                    variable_slot,
                    step_direction,
                } => {
                    let old_number = self.read_slot(variable_slot)?;
                    let new_number = match step_direction {
                        StepDirection::StepUp => old_number.checked_add(1)?,
                        StepDirection::StepDown => old_number.checked_sub(1)?,
                    };
                    self.write_slot(variable_slot, new_number)?;
                }
                CodeInstruction::JumpTo { target_index } => next_index = target_index as usize,
                CodeInstruction::JumpIfCompare {
                    comparison_operator,
                    jump_when,
                    left_operand,
                    right_operand,
                    target_index,
                } => {
                    let left_number = self.read_operand(left_operand)?;
                    let right_number = self.read_operand(right_operand)?;
                    if compare_numbers(comparison_operator, left_number, right_number) == jump_when
                    {
                        next_index = target_index as usize;
                    }
                }
                // A temporary value, which nothing reads again.
                CodeInstruction::UnsetSlot { .. } => {}
                CodeInstruction::ReturnValue { return_operand }
                | CodeInstruction::ReturnFromFile { return_operand } => {
                    return Some(match return_operand {
                        ValueOperand::ConstantItem(constant_index) => {
                            constant_values[constant_index as usize].clone()
                        }
                        _ => ScriptValue::IntegerNumber(self.read_operand(return_operand)?),
                    });
                }
                _ => return None,
            }
        }
        Some(ScriptValue::NullValue)
    }

    /// Gives the variables outside what the body left in them.
    fn give_numbers(&self) {
        for &(slot_index, number_place) in &self.place_items[..self.place_count] {
            if self.changed_bits >> slot_index & 1 != 0 {
                // Safety: the place is a whole number still: nothing else
                // ran since it was read.
                unsafe { *number_place = self.slot_numbers[slot_index as usize] };
            }
        }
    }
}

#[inline(always)]
fn compare_numbers(
    comparison_operator: ComparisonOperator,
    left_number: i64,
    right_number: i64,
) -> bool {
    match comparison_operator {
        ComparisonOperator::IsEqual | ComparisonOperator::IsIdentical => {
            left_number == right_number
        }
        ComparisonOperator::NotEqual | ComparisonOperator::NotIdentical => {
            left_number != right_number
        }
        ComparisonOperator::IsLess => left_number < right_number,
        ComparisonOperator::IsLessOrEqual => left_number <= right_number,
        ComparisonOperator::IsGreater => left_number > right_number,
        ComparisonOperator::IsGreaterOrEqual => left_number >= right_number,
    }
}

/// Runs a body of [`QuickBody::NumberSteps`]: what it returns, or `None`,
/// with nothing changed, when an interpreter has to.
fn run_number_steps(
    (instruction_items, variable_count): (&[CodeInstruction], u32),
    constant_values: &[ScriptValue],
    quick_values: &mut dyn QuickValues,
) -> Option<ScriptValue> {
    let mut number_slots = NumberSlots {
        quick_values,
        variable_count,
        slot_numbers: [0; MAX_QUICK_SLOTS as usize],
        known_bits: 0,
        changed_bits: 0,
        place_items: [(0, core::ptr::null_mut()); MAX_QUICK_PLACES],
        place_count: 0,
    };
    let given_value = number_slots.run_steps(instruction_items, constant_values)?;
    number_slots.give_numbers();
    Some(given_value)
}

/// Whether a body is only steps [`NumberSlots::run_steps`] knows, none of
/// which goes back. What is after a `return` that no step jumps over is
/// never reached.
fn has_number_steps(
    instruction_items: &[CodeInstruction],
    (variable_count, slot_count): (u32, u32),
) -> bool {
    if slot_count > MAX_QUICK_SLOTS {
        return false;
    }
    let mut last_target = 0;
    for (step_index, code_instruction) in instruction_items.iter().enumerate() {
        match *code_instruction {
            CodeInstruction::CopyValue { source_operand, .. }
            | CodeInstruction::WriteShared { source_operand, .. }
            | CodeInstruction::CheckType { source_operand, .. }
                if !matches!(source_operand, ValueOperand::ConstantItem(_)) => {}
            CodeInstruction::ReadShared { .. } | CodeInstruction::StepSlot { .. } => {}
            CodeInstruction::ArithmeticValue {
                arithmetic_operator:
                    ArithmeticOperator::AddOperator
                    | ArithmeticOperator::SubtractOperator
                    | ArithmeticOperator::MultiplyOperator,
                ..
            } => {}
            CodeInstruction::JumpTo { target_index }
            | CodeInstruction::JumpIfCompare { target_index, .. }
                if target_index as usize > step_index =>
            {
                last_target = last_target.max(target_index as usize);
            }
            CodeInstruction::UnsetSlot { variable_slot, .. } if variable_slot >= variable_count => {
            }
            CodeInstruction::ReturnValue { .. } | CodeInstruction::ReturnFromFile { .. } => {
                if last_target <= step_index {
                    return true;
                }
            }
            _ => return false,
        }
    }
    !instruction_items.is_empty()
}

/// The parts of a body `return $list[$key];` that gives a reference.
#[derive(Clone, Copy)]
pub(super) struct ElementParts {
    list_slot: u32,
    /// The index of the step that has the key: pieces of code that are the
    /// same but for their numbers share the program.
    key_index: u32,
    /// What the key's type is, when it is written.
    key_types: Option<TypeSet>,
}

/// Reads such a body; `None` for any other.
fn read_element_body(
    instruction_items: &[CodeInstruction],
    (variable_count, parameter_count): (u32, u32),
) -> Option<ElementParts> {
    let path_index = instruction_items.iter().position(|code_instruction| {
        matches!(code_instruction, CodeInstruction::ChangePath { .. })
    })?;
    let (type_steps, path_steps) = instruction_items.split_at(path_index);
    let &[
        CodeInstruction::ChangePath {
            result_slot,
            container_slot: list_slot,
            path_action: PathAction::TakeReference,
            key_count: 1,
            ..
        },
        CodeInstruction::PathKey {
            key_operand: Some(key_operand),
        },
        ref end_steps @ ..,
    ] = path_steps
    else {
        return None;
    };
    if list_slot >= parameter_count || result_slot < variable_count {
        return None;
    }
    let mut key_types = None;
    // The types of the parameters: the list's is read to a temporary value
    // and written back.
    let mut list_copy = None;
    for code_instruction in type_steps {
        match *code_instruction {
            CodeInstruction::ReadShared {
                target_slot,
                variable_slot,
                ..
            } if variable_slot == list_slot && target_slot >= variable_count => {
                list_copy = Some(target_slot);
            }
            CodeInstruction::CheckType {
                target_slot,
                source_operand: ValueOperand::SlotValue(source_slot),
                type_set,
                ..
            } if target_slot == source_slot => {
                if list_copy == Some(source_slot) {
                    if !type_set.has_types(TypeSet::ARRAY_TYPE) {
                        return None;
                    }
                } else if key_operand == ValueOperand::SlotValue(source_slot) && key_types.is_none()
                {
                    key_types = Some(type_set);
                } else {
                    return None;
                }
            }
            CodeInstruction::WriteShared {
                variable_slot,
                source_operand: ValueOperand::SlotValue(source_slot),
            } if variable_slot == list_slot && list_copy == Some(source_slot) => {}
            CodeInstruction::UnsetSlot { variable_slot, .. }
                if list_copy == Some(variable_slot) =>
            {
                list_copy = None;
            }
            _ => return None,
        }
    }
    if let ValueOperand::SlotValue(key_slot) = key_operand
        && key_slot >= parameter_count
    {
        return None;
    }
    let return_step = end_steps.iter().find(|code_instruction| {
        !matches!(code_instruction, CodeInstruction::UnsetSlot { variable_slot, .. }
            if *variable_slot >= variable_count && *variable_slot != result_slot)
    })?;
    matches!(return_step, CodeInstruction::ReturnValue { return_operand: ValueOperand::SlotValue(return_slot) }
        if *return_slot == result_slot)
    .then_some(ElementParts {
        list_slot,
        key_index: path_index as u32 + 1,
        key_types,
    })
}

/// Runs a body of [`QuickBody::GivenElement`]: the element's reference, or
/// `None`, with nothing changed but how the array is held, when an
/// interpreter has to.
fn share_given_element(
    element_parts: ElementParts,
    (instruction_items, constant_values): (&[CodeInstruction], &[ScriptValue]),
    quick_values: &mut dyn QuickValues,
) -> Option<ScriptValue> {
    let list_item = quick_values.find_shared_item(element_parts.list_slot)?;
    let CodeInstruction::PathKey {
        key_operand: Some(key_operand),
    } = instruction_items[element_parts.key_index as usize]
    else {
        return None;
    };
    let key_view = match key_operand {
        ValueOperand::ConstantValue(key_number) => ValueView::IntegerNumber(key_number),
        ValueOperand::ConstantItem(constant_index) => {
            view_value(&constant_values[constant_index as usize])?
        }
        ValueOperand::SlotValue(key_slot) => quick_values.view_plain_value(key_slot)?,
    };
    let (array_key, key_type) = match key_view {
        ValueView::IntegerNumber(key_number) => {
            (ArrayKey::WholeNumber(key_number), TypeSet::INTEGER_TYPE)
        }
        ValueView::TextBytes(key_bytes) => (find_text_key(key_bytes), TypeSet::TEXT_TYPE),
        _ => return None,
    };
    if element_parts
        .key_types
        .is_some_and(|key_types| !key_types.has_types(key_type))
    {
        return None;
    }
    // Safety: the reference is live, and nothing else looks at its value
    // while the element becomes a reference; a key that is a string is no
    // part of the array, which only its own values are.
    let array_value = unsafe { &mut *list_item }.find_array_mut()?;
    let place_index = array_value.find_own_place(array_key).ok().flatten()?;
    array_value
        .share_place(place_index)
        .map(ScriptValue::SharedValue)
}

impl PreparedProgram {
    /// How the body of a function can run, by its index.
    fn find_quick_body(&self, function_index: usize) -> QuickBody {
        let quick_bodies = self.quick_body_items.get_or_init(|| {
            (0..self.script_program.function_items.len())
                .map(|function_index| self.read_quick_body(function_index))
                .collect()
        });
        quick_bodies[function_index]
    }

    fn read_quick_body(&self, function_index: usize) -> QuickBody {
        let Some(DirectCall {
            function_block,
            parameter_count,
            required_count,
            kept_count_slot: None,
            ..
        }) = self.direct_call_items[function_index]
        else {
            return QuickBody::NotQuick;
        };
        let code_block = &self.bytecode_program.block_items[function_block as usize];
        let frame_layout = &self.bytecode_program.frame_items[code_block.frame_index];
        if required_count != parameter_count
            || self.script_program.function_items[function_index].is_unnamed
        {
            QuickBody::NotQuick
        } else if has_number_steps(
            &code_block.instruction_items,
            (frame_layout.variable_count, frame_layout.slot_count),
        ) {
            QuickBody::NumberSteps
        } else {
            read_element_body(
                &code_block.instruction_items,
                (frame_layout.variable_count, parameter_count),
            )
            .map_or(QuickBody::NotQuick, QuickBody::GivenElement)
        }
    }

    /// How its own code, which declares nothing, can run.
    fn read_quick_code(&self) -> QuickCode {
        let [code_block] = &self.bytecode_program.block_items[..] else {
            return QuickCode::NotQuick;
        };
        let frame_layout = &self.bytecode_program.frame_items[code_block.frame_index];
        let instruction_items = &code_block.instruction_items[..];
        if has_number_steps(
            instruction_items,
            (frame_layout.variable_count, frame_layout.slot_count),
        ) {
            return QuickCode::NumberSteps;
        }
        match read_quick_call(instruction_items, frame_layout.variable_count) {
            Some(quick_call) => QuickCode::OneCall(Box::new(quick_call)),
            None => QuickCode::NotQuick,
        }
    }

    /// The bytes its quick code takes besides its own.
    pub(super) fn count_quick_bytes(&self) -> usize {
        match self.quick_code.get() {
            Some(QuickCode::OneCall(quick_call)) => {
                size_of::<QuickCall>() + size_of_val(&*quick_call.argument_items)
            }
            _ => 0,
        }
    }
}

/// Reads code that is one call; `None` for any other.
fn read_quick_call(
    instruction_items: &[CodeInstruction],
    variable_count: u32,
) -> Option<QuickCall> {
    let Some(&CodeInstruction::FindFunction {
        target_slot: callee_slot,
        name_operand: ValueOperand::ConstantItem(_),
        find_kind: FindKind::VariableCall,
    }) = instruction_items.first()
    else {
        return None;
    };
    let mut argument_items = Vec::new();
    let mut step_index = 1;
    let mut first_slot = None;
    let (call_index, target_slot) = loop {
        let place_number = argument_items.len() as u32;
        let left_steps = &instruction_items[step_index..];
        let is_asked_step = |code_instruction: &CodeInstruction, wanted_use: AskedUse| {
            matches!(code_instruction, CodeInstruction::AskParameter {
                callee_slot: asked_callee,
                asked_place: AskedPlace::PlaceNumber(asked_number),
                asked_use,
                ..
            } if *asked_callee == callee_slot && *asked_number == place_number && *asked_use == wanted_use)
        };
        let (target_slot, read_offset, step_count, can_share) = match left_steps {
            [
                CodeInstruction::CallFound {
                    target_slot,
                    callee_slot: called_slot,
                    argument_slot,
                    argument_count,
                },
                ..,
            ] => {
                if *called_slot != callee_slot
                    || *argument_count != place_number
                    || first_slot.is_some_and(|first_slot| first_slot != *argument_slot)
                {
                    return None;
                }
                break (step_index, *target_slot);
            }
            // A variable, by reference when the function takes it so.
            [
                asked_step,
                CodeInstruction::JumpIfCompare { .. },
                CodeInstruction::ReadShared {
                    target_slot,
                    variable_slot,
                    ..
                },
                CodeInstruction::JumpTo { .. },
                CodeInstruction::ShareSlot {
                    target_slot: shared_target,
                    source_slot,
                },
                ..,
            ] if is_asked_step(asked_step, AskedUse::GiveAnswer)
                && target_slot == shared_target
                && variable_slot == source_slot =>
            {
                (*target_slot, 2, 5, true)
            }
            [
                CodeInstruction::CopyValue { target_slot, .. }
                | CodeInstruction::ReadShared {
                    target_slot,
                    is_taken: false,
                    ..
                },
                next_step,
                ..,
            ] => (
                *target_slot,
                0,
                1 + usize::from(is_asked_step(next_step, AskedUse::RefuseValue)),
                false,
            ),
            _ => return None,
        };
        if argument_items.len() == MAX_QUICK_ARGUMENTS
            || target_slot != *first_slot.get_or_insert(target_slot) + place_number
        {
            return None;
        }
        // Only the scope's variables, not another value of the code.
        if let CodeInstruction::CopyValue {
            source_operand: ValueOperand::SlotValue(source_slot),
            ..
        }
        | CodeInstruction::ReadShared {
            variable_slot: source_slot,
            ..
        } = left_steps[read_offset]
            && source_slot >= variable_count
        {
            return None;
        }
        argument_items.push(QuickArgument {
            step_index: (step_index + read_offset) as u32,
            can_share,
            is_asked: step_count > 1,
        });
        step_index += step_count;
    };
    // What the code does with the value: nothing, `return` or `$name = `.
    let mut value_slot = target_slot;
    let mut stored_slot = (target_slot < variable_count).then_some(target_slot);
    let mut is_returned = false;
    for code_instruction in &instruction_items[call_index + 1..] {
        match *code_instruction {
            CodeInstruction::UnsetSlot { variable_slot, .. } if variable_slot >= variable_count => {
            }
            CodeInstruction::ReadShared {
                target_slot,
                variable_slot,
                ..
            } if variable_slot == value_slot
                && target_slot >= variable_count
                && stored_slot.is_none() =>
            {
                value_slot = target_slot;
            }
            CodeInstruction::WriteShared {
                variable_slot,
                source_operand: ValueOperand::SlotValue(source_slot),
            } if source_slot == value_slot && stored_slot.is_none() => {
                stored_slot = Some(variable_slot);
            }
            CodeInstruction::ReturnFromFile {
                return_operand: ValueOperand::SlotValue(return_slot),
            } if return_slot == value_slot && stored_slot.is_none() => {
                is_returned = true;
                break;
            }
            _ => return None,
        }
    }
    Some(QuickCall {
        call_index: call_index as u32,
        argument_items: argument_items.into_boxed_slice(),
        stored_slot,
        is_returned,
        found_callee: core::cell::OnceCell::new(),
    })
}

/// The function of a quick call, as a run in an interpreter found it;
/// `None` before one did.
fn find_quick_callee(
    prepared_program: &PreparedProgram,
    quick_call: &QuickCall,
) -> Option<QuickCallee> {
    let kept_run = prepared_program.kept_run.take()?;
    let found_callee = match &kept_run.outside_function_items[..] {
        [outside_function] => {
            let lower_name = Rc::clone(&outside_function.lower_name);
            let mut shared_bits = 0;
            let mut is_quick = true;
            if let Some(sharing_bytes) = &outside_function.sharing_bytes {
                let spread_sharing = SpreadSharing::read_bytes(sharing_bytes);
                for (argument_index, quick_argument) in quick_call.argument_items.iter().enumerate()
                {
                    if quick_argument.is_asked && spread_sharing.is_shared(argument_index) {
                        shared_bits |= 1 << argument_index;
                        // A value where a variable has to be.
                        is_quick &= quick_argument.can_share;
                    }
                }
            }
            // Its messages come with the place of the call.
            #[cfg(nphp_runtime)]
            if crate::eval_glue::is_extension_function(&lower_name) {
                is_quick = false;
            }
            Some(QuickCallee {
                lower_name,
                eval_place: outside_function.eval_place,
                shared_bits,
                is_quick,
            })
        }
        _ => None,
    };
    prepared_program.kept_run.set(Some(kept_run));
    found_callee
}

/// Runs a function code from `eval` declared, by its place in the list of
/// them, with no interpreter: what it gives, or `None`, with nothing
/// changed, when one has to run it.
pub(crate) fn run_quick_function(
    shared_world: &RefCell<SharedWorld>,
    eval_place: u32,
    argument_count: u32,
    quick_values: &mut dyn QuickValues,
) -> Option<ScriptValue> {
    let shared_world = shared_world.borrow();
    let eval_function = &shared_world.eval_functions.function_items[eval_place as usize];
    let prepared_program = eval_function.find_program();
    let quick_body = prepared_program.find_quick_body(eval_function.function_index as usize);
    if matches!(quick_body, QuickBody::NotQuick) {
        return None;
    }
    let direct_call = prepared_program.direct_call_items[eval_function.function_index as usize]?;
    // Values past the parameters would be taken for the function's own
    // variables.
    if argument_count != direct_call.parameter_count
        || shared_world.nesting_depth >= MAX_EVAL_DEPTH
        || crate::script_clock::is_time_pending()
    {
        return None;
    }
    let bytecode_program = &prepared_program.bytecode_program;
    let code_block = &bytecode_program.block_items[direct_call.function_block as usize];
    let constant_values = &prepared_program.constant_values[..];
    match quick_body {
        QuickBody::NotQuick => None,
        QuickBody::NumberSteps => run_number_steps(
            (
                &code_block.instruction_items,
                bytecode_program.frame_items[code_block.frame_index].variable_count,
            ),
            constant_values,
            quick_values,
        ),
        QuickBody::GivenElement(element_parts) => share_given_element(
            element_parts,
            (&code_block.instruction_items, constant_values),
            quick_values,
        ),
    }
}

/// Runs the code of an `eval`, which was read before, with no interpreter:
/// what the `eval` gives, or `None`, with nothing changed, when one has to
/// run it.
pub(super) fn run_quick_code(
    eval_host: &mut dyn EvalHost,
    shared_world: &Rc<RefCell<SharedWorld>>,
    random_seed: u64,
    prepared_program: &Rc<PreparedProgram>,
    scope_count: u32,
) -> Result<Option<ScriptValue>, RunStop> {
    let quick_code = prepared_program
        .quick_code
        .get_or_init(|| prepared_program.read_quick_code());
    if crate::script_clock::is_time_pending() {
        return Ok(None);
    }
    let quick_call = match quick_code {
        QuickCode::NotQuick => return Ok(None),
        QuickCode::NumberSteps => {
            let code_block = &prepared_program.bytecode_program.block_items[0];
            let variable_count = prepared_program.bytecode_program.frame_items
                [code_block.frame_index]
                .variable_count;
            return Ok(run_number_steps(
                (&code_block.instruction_items, variable_count),
                &prepared_program.constant_values,
                &mut ScopeValues {
                    eval_host,
                    scope_count,
                },
            ));
        }
        QuickCode::OneCall(quick_call) => quick_call,
    };
    let quick_callee = match quick_call.found_callee.get() {
        Some(quick_callee) => quick_callee,
        None => match find_quick_callee(prepared_program, quick_call) {
            Some(quick_callee) => quick_call.found_callee.get_or_init(|| quick_callee),
            None => return Ok(None),
        },
    };
    if !quick_callee.is_quick
        || quick_call
            .stored_slot
            .is_some_and(|stored_slot| stored_slot >= scope_count)
    {
        return Ok(None);
    }
    let mut given_items = [GivenArgument::WholeNumber(0); MAX_QUICK_ARGUMENTS];
    let given_items = &mut given_items[..quick_call.argument_items.len()];
    if !list_given_arguments(
        prepared_program,
        (quick_call, quick_callee),
        scope_count,
        given_items,
    ) {
        return Ok(None);
    }
    if enter_nesting(shared_world).is_err() {
        return Ok(None);
    }
    let code_block = &prepared_program.bytecode_program.block_items[0];
    let call_rule = CallRule::create_code(
        prepared_program.script_program.file_items[code_block.file_index].is_strict,
    );
    let call_result = match quick_callee.eval_place {
        Some(eval_place) => read_given_arguments(eval_host, given_items).map(|argument_values| {
            call_eval_function(
                eval_host,
                shared_world,
                random_seed,
                (eval_place, argument_values),
                call_rule,
            )
        }),
        None => eval_host.call_host_values(&quick_callee.lower_name, given_items, call_rule),
    };
    let Some(call_result) = call_result else {
        shared_world.borrow_mut().nesting_depth -= 1;
        return Ok(None);
    };
    let host_messages = match call_result {
        Ok(_) if quick_callee.eval_place.is_none() => eval_host.take_host_messages(),
        _ => Vec::new(),
    };
    let call_result = match call_result {
        Ok(given_value) if host_messages.is_empty() => Ok(given_value),
        call_result => report_quick_call(
            eval_host,
            shared_world,
            random_seed,
            (prepared_program, quick_call.call_index as usize),
            call_result,
            host_messages,
        ),
    };
    shared_world.borrow_mut().nesting_depth -= 1;
    let given_value = settle_given_value(call_result?);
    if let Some(stored_slot) = quick_call.stored_slot {
        return match eval_host.write_scope_value(stored_slot, given_value) {
            Ok(()) => Ok(Some(ScriptValue::NullValue)),
            Err(instruction_failure) => Err(place_quick_failure(
                eval_host,
                shared_world,
                random_seed,
                (prepared_program, quick_call.call_index as usize),
                instruction_failure,
            )),
        };
    }
    Ok(Some(if quick_call.is_returned {
        given_value
    } else {
        ScriptValue::NullValue
    }))
}

/// The value of a reference a function gave; any other as it is.
fn settle_given_value(given_value: ScriptValue) -> ScriptValue {
    match given_value {
        ScriptValue::SharedValue(shared_value) => {
            read_item(shared_value.find_value()).unwrap_or(ScriptValue::NullValue)
        }
        ScriptValue::NoValue => ScriptValue::NullValue,
        given_value => given_value,
    }
}

/// Writes the values of a quick call in `given_items`, each variable by
/// reference where the function takes it so; `false` when a step there is
/// another now.
fn list_given_arguments<'given>(
    prepared_program: &'given PreparedProgram,
    (quick_call, quick_callee): (&QuickCall, &QuickCallee),
    scope_count: u32,
    given_items: &mut [GivenArgument<'given>],
) -> bool {
    let instruction_items = &prepared_program.bytecode_program.block_items[0].instruction_items;
    for (argument_index, (given_item, quick_argument)) in given_items
        .iter_mut()
        .zip(&quick_call.argument_items)
        .enumerate()
    {
        let read_operand = match instruction_items[quick_argument.step_index as usize] {
            CodeInstruction::CopyValue { source_operand, .. } => source_operand,
            CodeInstruction::ReadShared { variable_slot, .. } => {
                ValueOperand::SlotValue(variable_slot)
            }
            _ => return false,
        };
        *given_item = match read_operand {
            ValueOperand::ConstantValue(whole_number) => GivenArgument::WholeNumber(whole_number),
            ValueOperand::ConstantItem(constant_index) => GivenArgument::WrittenValue(
                &prepared_program.constant_values[constant_index as usize],
            ),
            ValueOperand::SlotValue(slot_index) if slot_index < scope_count => {
                GivenArgument::ScopeVariable {
                    slot_index,
                    is_shared: quick_callee.shared_bits >> argument_index & 1 != 0,
                }
            }
            ValueOperand::SlotValue(_) => return false,
        };
    }
    true
}

/// The messages of a quick call are shown, or its failure gets its place,
/// by an interpreter at the call's step.
#[cold]
#[inline(never)]
fn report_quick_call(
    eval_host: &mut dyn EvalHost,
    shared_world: &Rc<RefCell<SharedWorld>>,
    random_seed: u64,
    (prepared_program, call_index): (&Rc<PreparedProgram>, usize),
    call_result: Result<ScriptValue, InstructionFailure>,
    host_messages: Vec<(i64, String)>,
) -> Result<ScriptValue, RunStop> {
    let is_script_scope = eval_host.is_script_running();
    let mut random_source = RandomSource::create_from_seed(random_seed);
    let mut nested_interpreter = create_interpreter(
        prepared_program,
        &mut random_source,
        OutputTarget::OutputBuffer(Vec::new()),
        Some(eval_host),
        Rc::clone(shared_world),
        create_first_cells(prepared_program),
        is_script_scope,
    );
    nested_interpreter.arrived_program = Some(prepared_program);
    let report_result = match call_result {
        Ok(given_value) => {
            for (error_level, error_message) in host_messages {
                nested_interpreter.add_message(error_level, error_message);
            }
            nested_interpreter
                .report_notices(0, call_index)
                .map(|()| given_value)
        }
        Err(instruction_failure) => {
            Err(nested_interpreter.create_failure(0, call_index, instruction_failure))
        }
    };
    let flush_result = nested_interpreter.flush_to_host();
    let given_value = report_result?;
    flush_result?;
    Ok(given_value)
}

/// [`report_quick_call`] of a failure after the call.
#[cold]
#[inline(never)]
fn place_quick_failure(
    eval_host: &mut dyn EvalHost,
    shared_world: &Rc<RefCell<SharedWorld>>,
    random_seed: u64,
    call_place: (&Rc<PreparedProgram>, usize),
    instruction_failure: InstructionFailure,
) -> RunStop {
    match report_quick_call(
        eval_host,
        shared_world,
        random_seed,
        call_place,
        Err(instruction_failure),
        Vec::new(),
    ) {
        Err(run_stop) => run_stop,
        Ok(_) => unreachable!("a failure stays one"),
    }
}
