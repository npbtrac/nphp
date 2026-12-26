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

/// Joins `$shared <operator>= $right` of a variable used with `&` in one
/// [`RunInstruction::ChangeShared`]: where the end of the temporary value
/// comes right after, nothing else reads it.
pub(super) fn join_shared_changes(
    run_instruction_items: &mut [RunInstruction],
    joined_range: &Range<usize>,
) {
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
