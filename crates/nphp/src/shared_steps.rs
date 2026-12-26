//! The steps of variables used with `&` (epic 19, story 3): what reads
//! and writes the value of a reference, makes one, and runs a `foreach`
//! by reference. Code from `eval` has none, so its runtime is without
//! them.

use super::{ScriptInterpreter, *};

impl ScriptInterpreter<'_> {
    /// One of these steps, as [`Self::run_general_step`] runs the others.
    #[inline(never)]
    pub(super) fn run_shared_step(
        &mut self,
        code_instruction: CodeInstruction,
        instruction_index: &mut usize,
    ) -> Result<(), InstructionFailure> {
        match code_instruction {
            CodeInstruction::ReadShared {
                target_slot,
                variable_slot,
                frame_index,
                is_quiet,
                is_taken,
            } => self.read_shared(
                target_slot,
                (variable_slot, frame_index),
                (is_quiet, is_taken),
            ),
            CodeInstruction::WriteShared {
                variable_slot,
                source_operand,
            } => self.write_shared(variable_slot, source_operand),
            CodeInstruction::ShareSlot {
                target_slot,
                source_slot,
            } => self.share_slot(target_slot, source_slot),
            CodeInstruction::ShareSpread {
                array_slot,
                source_slot,
                text_index,
            } => self.share_spread(array_slot, source_slot, text_index),
            CodeInstruction::BindResult {
                target_slot,
                source_slot,
                text_index,
            } => {
                let is_reference = matches!(
                    self.slot_cells[source_slot as usize],
                    ScriptValue::SharedValue(_)
                );
                if !is_reference && let Some(text_index) = text_index {
                    let message_text = String::from_utf8_lossy(
                        &self.bytecode_program.text_items[text_index as usize],
                    )
                    .into_owned();
                    self.add_message(E_NOTICE, message_text);
                }
                if target_slot != NO_RESULT_SLOT {
                    if is_reference {
                        let source_value = self.take_slot(source_slot);
                        self.write_slot(target_slot, source_value);
                    } else {
                        self.write_shared(target_slot, ValueOperand::SlotValue(source_slot))?;
                    }
                }
                self.check_messages()
            }
            CodeInstruction::StartSharedWalk {
                list_slot,
                walked_slot,
            } => self.start_shared_walk(list_slot, walked_slot),
            CodeInstruction::WalkShared {
                list_slot,
                walked_slot,
                value_slot,
                key_slot,
                target_index,
            } => {
                if self.walk_shared([list_slot + 1, walked_slot, value_slot, key_slot])? {
                    *instruction_index = target_index as usize;
                    Ok(())
                } else {
                    self.check_messages()
                }
            }
            CodeInstruction::StartPlainWalk {
                list_slot,
                walked_slot,
                plain_slot,
                read_slots,
                target_index,
            } => {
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
                        self.write_slot(list_slot, ScriptValue::IntegerNumber(0));
                        let instruction_items = &self.bytecode_program.block_items
                            [self.running_block]
                            .instruction_items;
                        if let Some(whole_body) = WholeBody::read_body(
                            &instruction_items[*instruction_index..],
                            plain_slot,
                        ) {
                            whole_body
                                .turn_elements(&mut self.slot_cells, [list_slot, walked_slot]);
                        }
                    }
                    None => *instruction_index = target_index as usize,
                }
                Ok(())
            }
            CodeInstruction::TurnPlainWalk {
                list_slot,
                walked_slot,
                value_slot,
                plain_slot,
                target_index,
            } => {
                if turn_plain_walk(&mut self.slot_cells, [list_slot, walked_slot, plain_slot]) {
                    *instruction_index = target_index as usize;
                    return Ok(());
                }
                self.end_plain_walk([list_slot, walked_slot, value_slot])
            }
            CodeInstruction::EndSharedWalk { list_slot } => {
                if let ScriptValue::IntegerNumber(record_address) = self.take_slot(list_slot + 1) {
                    // Safety: the slot is the loop's, which ends once.
                    unsafe { crate::walk_records::end_walk(record_address as u64) };
                }
                self.write_slot(list_slot, ScriptValue::NoValue);
                Ok(())
            }
            _ => unreachable!("a step of another kind"),
        }
    }

    /// `$name` of a variable used with `&`: the value of its reference,
    /// when it has one.
    #[inline(never)]
    pub(super) fn read_shared(
        &mut self,
        target_slot: u32,
        (variable_slot, frame_index): (u32, u32),
        (is_quiet, is_taken): (bool, bool),
    ) -> Result<(), InstructionFailure> {
        let variable_cell = &mut self.slot_cells[variable_slot as usize];
        let found_value = match variable_cell {
            ScriptValue::SharedValue(shared_value) => {
                let held_value = shared_value.find_value();
                if is_taken && held_value.view_array().is_some() {
                    let empty_array = ItemValue::create_array(ArrayValue::create_empty());
                    take_item(shared_value.swap_value(empty_array))
                } else {
                    read_item(held_value)
                }
                .ok_or_else(create_text_failure)?
            }
            _ => match copy_or_take(variable_cell, is_taken) {
                Some(found_value) => found_value,
                None => {
                    if !is_quiet {
                        let variable_name = self
                            .bytecode_program
                            .find_variable_names(self.script_program, frame_index as usize)
                            .find_name(variable_slot as usize)
                            .unwrap_or_default();
                        let mut error_message = String::new();
                        let _ = NameFailure::UnsetName(variable_name.as_bytes())
                            .write_message(&mut error_message);
                        self.add_message(E_WARNING, error_message);
                    }
                    ScriptValue::NullValue
                }
            },
        };
        self.write_slot(target_slot, found_value);
        self.check_messages()
    }

    /// `$name = ...` of a variable used with `&`.
    #[inline(never)]
    pub(super) fn write_shared(
        &mut self,
        variable_slot: u32,
        source_operand: ValueOperand,
    ) -> Result<(), InstructionFailure> {
        let source_value = self.read_operand_value(source_operand)?;
        match &self.slot_cells[variable_slot as usize] {
            ScriptValue::SharedValue(shared_value) => {
                let shared_value = shared_value.clone();
                let new_value = create_item(source_value).ok_or_else(create_text_failure)?;
                shared_value.replace_value(new_value);
            }
            _ => self.slot_cells[variable_slot as usize] = source_value,
        }
        Ok(())
    }

    /// `$target = &$source`.
    #[inline(never)]
    fn share_slot(&mut self, target_slot: u32, source_slot: u32) -> Result<(), InstructionFailure> {
        let source_cell = &mut self.slot_cells[source_slot as usize];
        let shared_value = match source_cell {
            ScriptValue::SharedValue(shared_value) => shared_value.clone(),
            _ => {
                let held_value = match core::mem::take(source_cell) {
                    ScriptValue::NoValue => ScriptValue::NullValue,
                    held_value => held_value,
                };
                let shared_value = create_item(held_value)
                    .and_then(ReferenceValue::create_reference)
                    .ok_or_else(create_text_failure)?;
                *source_cell = ScriptValue::SharedValue(shared_value.clone());
                shared_value
            }
        };
        self.slot_cells[target_slot as usize] = ScriptValue::SharedValue(shared_value);
        Ok(())
    }

    /// The start of a `foreach` by reference
    /// ([`CodeInstruction::StartSharedWalk`]).
    #[inline(never)]
    fn start_shared_walk(
        &mut self,
        list_slot: u32,
        walked_slot: u32,
    ) -> Result<(), InstructionFailure> {
        if walked_slot != list_slot {
            let walked_view =
                view_value(&self.slot_cells[walked_slot as usize]).unwrap_or(ValueView::NullValue);
            if !matches!(walked_view, ValueView::ArrayItems(_)) {
                let mut warning_text = String::new();
                let _ = write_walk_warning(walked_view, &mut warning_text);
                self.add_message(E_WARNING, warning_text);
                return self.check_messages();
            }
            let record_address =
                crate::walk_records::start_walk().ok_or_else(create_text_failure)?;
            self.write_slot(
                list_slot + 1,
                ScriptValue::IntegerNumber(record_address as i64),
            );
            return Ok(());
        }
        let walked_value = match self.take_slot(list_slot) {
            ScriptValue::SharedValue(shared_value) => shared_value,
            walked_value => create_item(walked_value)
                .and_then(ReferenceValue::create_reference)
                .ok_or_else(create_text_failure)?,
        };
        let walked_value = if walked_value.find_value().view_array().is_some() {
            walked_value
        } else {
            let mut warning_text = String::new();
            let _ = write_walk_warning(walked_value.view_value(), &mut warning_text);
            self.add_message(E_WARNING, warning_text);
            ReferenceValue::create_reference(ItemValue::create_array(ArrayValue::create_empty()))
                .ok_or_else(create_text_failure)?
        };
        let record_address = crate::walk_records::start_walk().ok_or_else(create_text_failure)?;
        self.write_slot(list_slot, ScriptValue::SharedValue(walked_value));
        self.write_slot(
            list_slot + 1,
            ScriptValue::IntegerNumber(record_address as i64),
        );
        self.check_messages()
    }

    /// [`CodeInstruction::ShareSpread`].
    #[cold]
    #[inline(never)]
    fn share_spread(
        &mut self,
        array_slot: u32,
        source_slot: u32,
        text_index: u32,
    ) -> Result<(), InstructionFailure> {
        let spread_sharing =
            SpreadSharing::read_bytes(&self.bytecode_program.text_items[text_index as usize]);
        if source_slot == NO_RESULT_SLOT {
            let value_array = match self.take_slot(array_slot) {
                ScriptValue::ArrayItems(value_array) => value_array,
                other_value => {
                    self.write_slot(array_slot, other_value);
                    return Ok(());
                }
            };
            let mut warning_items = Vec::new();
            let value_array = value_array
                .settle_arguments(spread_sharing, |argument_position| {
                    let mut warning_text = String::new();
                    let _ = spread_sharing.write_warning(argument_position, &mut warning_text);
                    warning_items.push(warning_text);
                })
                .ok_or_else(create_text_failure)?;
            self.write_slot(array_slot, ScriptValue::ArrayItems(value_array));
            for warning_text in warning_items {
                self.add_message(E_WARNING, warning_text);
            }
            return self.check_messages();
        }
        let first_position = match self.slot_cells.get(array_slot as usize) {
            Some(ScriptValue::ArrayItems(value_array)) if array_slot != NO_RESULT_SLOT => {
                value_array.find_view().count_elements()
            }
            _ => 0,
        };
        let share_result = match &mut self.slot_cells[source_slot as usize] {
            ScriptValue::ArrayItems(array_value) => {
                array_value.share_elements(first_position, spread_sharing)
            }
            ScriptValue::SharedValue(shared_value) => {
                // Safety: nothing else looks at the value while this runs.
                match unsafe { &mut *shared_value.find_value_mut() }.find_array_mut() {
                    Some(array_value) => array_value.share_elements(first_position, spread_sharing),
                    None => Ok(()),
                }
            }
            _ => Ok(()),
        };
        share_result.map_err(|array_failure| OperationFailure::from(array_failure).into())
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

    /// The next turn of a `foreach` by reference: whether there is one.
    #[inline(never)]
    pub(super) fn walk_shared(
        &mut self,
        [record_slot, walked_slot, value_slot, key_slot]: [u32; 4],
    ) -> Result<bool, InstructionFailure> {
        let ScriptValue::IntegerNumber(record_number) = self.slot_cells[record_slot as usize]
        else {
            return Ok(false);
        };
        let record_address = record_number as u64;
        if key_slot != NO_RESULT_SLOT
            && let Some(item_place) =
                turn_shared_loop(&mut self.slot_cells, [record_slot, walked_slot, value_slot])
        {
            self.write_walked_key(walked_slot, key_slot, item_place)?;
            return Ok(true);
        }
        self.walk_slowly(record_address, [walked_slot, value_slot, key_slot])
    }

    /// [`Self::walk_shared`] for the first turn, the last one, and one
    /// after something else changed the array or the loop's variable.
    #[cold]
    #[inline(never)]
    fn walk_slowly(
        &mut self,
        record_address: u64,
        [walked_slot, value_slot, key_slot]: [u32; 3],
    ) -> Result<bool, InstructionFailure> {
        // The loop's variable may be the array's: the reference is kept.
        let walked_cell = &mut self.slot_cells[walked_slot as usize];
        let kept_reference = match walked_cell {
            ScriptValue::SharedValue(shared_value) => Some(shared_value.clone()),
            _ => None,
        };
        let Some(walked_item) = walked_cell.see_through_mut().find_item_mut() else {
            return Ok(false);
        };
        // Safety: the slot has the record of the loop, which goes on.
        let found_element = unsafe { crate::walk_records::find_next(record_address, walked_item) };
        let (shared_value, item_place) = match found_element {
            Ok(found_element) => found_element,
            Err(crate::walk_records::WalkEnd::LastElement) => return Ok(false),
            Err(crate::walk_records::WalkEnd::OtherValue) => {
                let mut warning_text = String::new();
                let walked_view =
                    view_argument(self.slot_cells[walked_slot as usize].see_through());
                let _ = write_walk_warning(walked_view, &mut warning_text);
                self.add_message(E_WARNING, warning_text);
                return Ok(false);
            }
            Err(crate::walk_records::WalkEnd::ArrayFailed(array_failure)) => {
                return Err(OperationFailure::from(array_failure).into());
            }
        };
        if key_slot != NO_RESULT_SLOT {
            self.write_walked_key(walked_slot, key_slot, item_place)?;
        }
        self.write_slot(value_slot, ScriptValue::SharedValue(shared_value));
        let settle_last = |walked_item: &mut ItemValue| {
            // Safety: as above.
            unsafe { crate::walk_records::settle_last(record_address, walked_item, item_place) };
        };
        match &kept_reference {
            // Safety: nothing looks at the reference's value here.
            Some(shared_value) => settle_last(unsafe { &mut *shared_value.find_value_mut() }),
            None => {
                if let Some(walked_item) = self.slot_cells[walked_slot as usize].find_item_mut() {
                    settle_last(walked_item);
                }
            }
        }
        Ok(true)
    }

    /// The key of the element a `foreach` by reference is at.
    fn write_walked_key(
        &mut self,
        walked_slot: u32,
        key_slot: u32,
        item_place: usize,
    ) -> Result<(), InstructionFailure> {
        let walked_cell = self.slot_cells[walked_slot as usize].see_through();
        let ValueView::ArrayItems(array_view) = view_argument(walked_cell) else {
            return Ok(());
        };
        let found_key = match array_view.find_place_text(item_place) {
            Some(key_text) => ScriptValue::TextString(
                read_key_text(item_place, key_text).ok_or_else(create_text_failure)?,
            ),
            None => match array_view.find_place_key(item_place) {
                ArrayKey::WholeNumber(key_number) => ScriptValue::IntegerNumber(key_number),
                ArrayKey::TextKey(_) => unreachable!("it has no string"),
            },
        };
        self.write_slot(key_slot, found_key);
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
    AddWhole,
    SubtractWhole,
    MultiplyWhole,
    CopyWhole,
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
                whole_operator: WholeOperator::CopyWhole,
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
                        ArithmeticOperator::AddOperator => WholeOperator::AddWhole,
                        ArithmeticOperator::SubtractOperator => WholeOperator::SubtractWhole,
                        ArithmeticOperator::MultiplyOperator => WholeOperator::MultiplyWhole,
                        _ => return None,
                    };
                    (whole_operator, target_slot, left_operand, right_operand)
                }
                CodeInstruction::StepSlot {
                    variable_slot,
                    step_direction,
                } => (
                    match step_direction {
                        StepDirection::StepUp => WholeOperator::AddWhole,
                        StepDirection::StepDown => WholeOperator::SubtractWhole,
                    },
                    variable_slot,
                    ValueOperand::SlotValue(variable_slot),
                    ValueOperand::ConstantValue(1),
                ),
                CodeInstruction::CopyValue {
                    target_slot,
                    source_operand,
                } => (
                    WholeOperator::CopyWhole,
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
            ValueOperand::ConstantValue(whole_number) => {
                WholeSource::WrittenNumber(i64::from(whole_number))
            }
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
                    WholeOperator::AddWhole => left_number.checked_add(right_number),
                    WholeOperator::SubtractWhole => left_number.checked_sub(right_number),
                    WholeOperator::MultiplyWhole => left_number.checked_mul(right_number),
                    WholeOperator::CopyWhole => Some(left_number),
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
                slot_cells[slot_index as usize] = ScriptValue::IntegerNumber(whole_value);
            }
        }
        slot_cells[list_slot as usize] = ScriptValue::IntegerNumber(turned_count as i64);
    }

    /// Whether the step adds the same number to a variable in each turn,
    /// and no other step has to do with that variable: `$count++`.
    fn is_counter(&self, whole_step: WholeStep) -> bool {
        let WholeStep {
            whole_operator: WholeOperator::AddWhole | WholeOperator::SubtractWhole,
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
        WholeOperator::SubtractWhole => first_number.checked_sub(changed_number),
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
fn replace_shared_number(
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

/// The next turn of a `foreach` by reference the quick way
/// ([`crate::walk_records::turn_quickly`]): the element's place, or `None`,
/// with nothing done.
#[inline(always)]
pub(super) fn turn_shared_loop(
    slot_cells: &mut [ScriptValue],
    [record_slot, walked_slot, value_slot]: [u32; 3],
) -> Option<usize> {
    let Some(&ScriptValue::IntegerNumber(record_number)) = slot_cells.get(record_slot as usize)
    else {
        return None;
    };
    let [walked_cell, value_cell] = slot_cells
        .get_disjoint_mut([walked_slot as usize, value_slot as usize])
        .ok()?;
    let walked_item = walked_cell.see_through_mut().find_item_mut()?;
    let value_item = value_cell.find_item_mut()?;
    // Safety: the slot has the record of the loop, which goes on.
    unsafe { crate::walk_records::turn_quickly(record_number as u64, walked_item, value_item) }
}

/// The whole number in the reference a variable has.
#[inline(always)]
pub(super) fn read_shared_number(slot_cells: &[ScriptValue], shared_slot: u32) -> Option<i64> {
    match slot_cells.get(shared_slot as usize)? {
        ScriptValue::SharedValue(shared_value) => match shared_value.find_value() {
            ItemValue::IntegerNumber(shared_number) => Some(*shared_number),
            _ => None,
        },
        _ => None,
    }
}

/// Puts a slot's whole number over the one in the reference a variable
/// has; `false`, with nothing done, for any other values.
#[inline(always)]
pub(super) fn write_shared_number(
    slot_cells: &[ScriptValue],
    shared_slot: u32,
    source_slot: u32,
) -> bool {
    match (
        slot_cells.get(shared_slot as usize),
        slot_cells.get(source_slot as usize),
    ) {
        (
            Some(ScriptValue::SharedValue(shared_value)),
            Some(ScriptValue::IntegerNumber(new_number)),
        ) => replace_shared_number(shared_value, |_| Some(*new_number)),
        _ => false,
    }
}

/// A [`RunInstruction::ChangeShared`] of whole numbers; `false`, with
/// nothing done, for any other values and for a result that is none.
#[inline(always)]
pub(super) fn change_shared_number(
    slot_cells: &[ScriptValue],
    arithmetic_operator: ArithmeticOperator,
    [shared_slot, right_slot]: [u32; 2],
    right_number: i64,
) -> bool {
    let right_number = match slot_cells.get(right_slot as usize) {
        Some(ScriptValue::IntegerNumber(right_number)) => *right_number,
        None if right_slot == NO_RESULT_SLOT => right_number,
        _ => return false,
    };
    let Some(ScriptValue::SharedValue(shared_value)) = slot_cells.get(shared_slot as usize) else {
        return false;
    };
    replace_shared_number(shared_value, |left_number| match arithmetic_operator {
        ArithmeticOperator::AddOperator => left_number.checked_add(right_number),
        ArithmeticOperator::SubtractOperator => left_number.checked_sub(right_number),
        ArithmeticOperator::MultiplyOperator => left_number.checked_mul(right_number),
        _ => None,
    })
}

/// `$result = &$container[<key>]` of an element that is a reference:
/// `false`, with nothing done, for any other.
#[inline(always)]
pub(super) fn take_shared_element(
    slot_cells: &mut [ScriptValue],
    [result_slot, container_slot, key_slot]: [u32; 3],
    key_number: i64,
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
    match arithmetic_operator {
        ArithmeticOperator::AddOperator => left_number.checked_add(right_number),
        ArithmeticOperator::SubtractOperator => left_number.checked_sub(right_number),
        ArithmeticOperator::MultiplyOperator => left_number.checked_mul(right_number),
        _ => None,
    }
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
                ..,
            ] if result_slot != NO_RESULT_SLOT => {
                let (key_slot, key_number) = match key_operand {
                    ValueOperand::SlotValue(key_slot) => (key_slot, 0),
                    ValueOperand::ConstantValue(key_number) => {
                        (NO_RESULT_SLOT, i64::from(key_number))
                    }
                    ValueOperand::ConstantItem(_) => continue,
                };
                RunInstruction::TakeElement {
                    result_slot,
                    container_slot,
                    key_slot,
                    key_number,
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
                RunInstruction::ComputeShared {
                    arithmetic_operator,
                    target_slot,
                    left_slot,
                    right_slot,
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

/// Joins `$shared <operator>= $right` of a variable used with `&` in one
/// [`RunInstruction::ChangeShared`]: where the end of the temporary value
/// comes right after, nothing else reads it.
pub(super) fn join_shared_changes(
    run_instruction_items: &mut [RunInstruction],
    joined_range: &Range<usize>,
) {
    choose_shared_steps(run_instruction_items, joined_range);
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
                _ => continue,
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
                run_instruction_items[read_index + 3],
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
                after_index: read_index as u32 + 4,
            };
        }
    }
}
