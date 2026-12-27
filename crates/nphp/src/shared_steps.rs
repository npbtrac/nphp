//! The steps of variables used with `&` (epic 19, story 3): what reads
//! and writes the value of a reference, makes one, and runs a `foreach`
//! by reference.

#[cfg(not(nphp_runtime))]
use super::quick_shared::turn_plain_walk;
use super::{ScriptInterpreter, *};
use crate::reference_blocks::AskedUse;
use crate::script_bytecode::{AskedPlace, SharingSource, find_added_slot};
use crate::shared_arguments::describe_sharing;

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
                (is_quiet, is_taken.then_some(*instruction_index)),
            ),
            CodeInstruction::WriteShared {
                variable_slot,
                source_operand,
            } => self.write_shared(variable_slot, source_operand),
            CodeInstruction::ShareSlot {
                target_slot,
                source_slot,
            } => self.share_slot(target_slot, source_slot),
            #[cfg(not(nphp_runtime))]
            CodeInstruction::ShareGlobal {
                target_slot,
                global_slot,
            } => {
                let shared_value = share_cell(&mut self.find_script_cells()[global_slot as usize])?;
                self.slot_cells[target_slot as usize] = shared_value;
                Ok(())
            }
            CodeInstruction::LinkByName {
                linked_slot,
                name_operand,
                frame_index,
                is_stored,
                checked_slot,
                own_frame,
            } => self.link_by_name(
                (linked_slot, is_stored),
                (name_operand, frame_index),
                [checked_slot, own_frame],
            ),
            CodeInstruction::ShareSpread {
                array_slot,
                source_slot,
                sharing_source: SharingSource::WrittenText(text_index),
            } => {
                let text_items = &self.bytecode_program.text_items;
                let spread_sharing = SpreadSharing::read_bytes(&text_items[text_index as usize]);
                self.share_spread(array_slot, source_slot, spread_sharing)
            }
            CodeInstruction::ShareSpread {
                array_slot,
                source_slot,
                sharing_source:
                    SharingSource::FoundCallee {
                        callee_slot,
                        sharing_way,
                    },
            } => match self.find_outside_sharing(callee_slot) {
                Some(sharing_bytes) => self.share_spread(
                    array_slot,
                    source_slot,
                    SpreadSharing::read_bytes(&sharing_bytes).use_way(sharing_way),
                ),
                None => Ok(()),
            },
            CodeInstruction::AskParameter {
                target_slot,
                callee_slot,
                asked_place,
                asked_use,
            } => {
                let is_shared = self.ask_parameter(callee_slot, asked_place, asked_use)?;
                self.write_integer(target_slot, i64::from(is_shared));
                self.check_messages()
            }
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
            #[cfg(not(nphp_runtime))]
            CodeInstruction::StartPlainWalk {
                list_slot,
                walked_slot,
                plain_slot,
                read_slots,
                target_index,
            } => {
                let is_started = self.start_plain_walk(
                    [list_slot, walked_slot, plain_slot],
                    read_slots,
                    *instruction_index,
                );
                if !is_started {
                    *instruction_index = target_index as usize;
                }
                Ok(())
            }
            #[cfg(not(nphp_runtime))]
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
                self.write_unset(list_slot);
                Ok(())
            }
            _ => unreachable!("a step of another kind"),
        }
    }

    /// `$name` of a variable used with `&`: the value of its reference,
    /// when it has one. An array is taken from it when `taken_for`, the
    /// index of the step that changes it, is there and can't refuse it.
    #[inline(never)]
    pub(super) fn read_shared(
        &mut self,
        target_slot: u32,
        (variable_slot, frame_index): (u32, u32),
        (is_quiet, taken_for): (bool, Option<usize>),
    ) -> Result<(), InstructionFailure> {
        // `$list += 5` stops the script, and what runs at its end still
        // finds the list.
        let is_taken = taken_for.is_some_and(|change_index| {
            let code_block = &self.bytecode_program.block_items[self.running_block];
            match code_block.instruction_items.get(change_index) {
                Some(&change_step) => find_added_slot(change_step).is_none_or(|added_slot| {
                    added_slot != NO_RESULT_SLOT
                        && matches!(
                            self.slot_cells[added_slot as usize],
                            ScriptValue::ArrayItems(_)
                        )
                }),
                None => false,
            }
        });
        let variable_cell = &mut self.slot_cells[variable_slot as usize];
        let found_value = match variable_cell {
            ScriptValue::SharedValue(shared_value) => copy_or_take_shared(shared_value, is_taken)?,
            _ => match copy_or_take(variable_cell, is_taken)? {
                Some(found_value) => found_value,
                None => {
                    if !is_quiet {
                        // `$GLOBALS['name']`, of the script's own.
                        let is_global = frame_index == GLOBAL_FRAME;
                        let named_frame = if is_global { 0 } else { frame_index as usize };
                        let variable_name = self
                            .bytecode_program
                            .find_variable_names(self.script_program, named_frame)
                            .find_name(variable_slot as usize)
                            .unwrap_or_default();
                        let name_failure = match is_global {
                            true => NameFailure::UnsetGlobal(variable_name.as_bytes()),
                            false => NameFailure::UnsetName(variable_name.as_bytes()),
                        };
                        let mut error_message = String::new();
                        let _ = name_failure.write_message(&mut error_message);
                        self.add_message(E_WARNING, error_message);
                    }
                    ScriptValue::NullValue
                }
            },
        };
        self.give_call_result(target_slot, found_value)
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
        let shared_value = share_cell(&mut self.slot_cells[source_slot as usize])?;
        self.slot_cells[target_slot as usize] = shared_value;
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
                let warning_text = create_walk_warning(walked_view);
                self.add_walk_warning(warning_text);
                return self.check_messages();
            }
            let record_address =
                crate::walk_records::start_walk().ok_or_else(create_text_failure)?;
            self.write_integer(list_slot + 1, record_address as i64);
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
            let warning_text = create_walk_warning(walked_value.view_value());
            self.add_walk_warning(warning_text);
            ReferenceValue::create_reference(ItemValue::create_array(ArrayValue::create_empty()))
                .ok_or_else(create_text_failure)?
        };
        let record_address = crate::walk_records::start_walk().ok_or_else(create_text_failure)?;
        self.write_slot(list_slot, ScriptValue::SharedValue(walked_value));
        self.write_integer(list_slot + 1, record_address as i64);
        self.check_messages()
    }

    /// What a function takes and gives by reference that the program
    /// doesn't have, by its name in lower case.
    #[cold]
    #[inline(never)]
    pub(super) fn describe_outside_function(&mut self, lower_name: &[u8]) -> Option<Box<[u8]>> {
        let shared_world = self.shared_world.borrow();
        if shared_world.has_eval_function(lower_name) {
            return shared_world.describe_eval_function(lower_name);
        }
        drop(shared_world);
        self.eval_host.as_mut()?.describe_host_function(lower_name)
    }

    /// The same of the function a call found, whose number is in the slot;
    /// `None` too for one of the program's own.
    fn find_outside_sharing(&mut self, callee_slot: u32) -> Option<Rc<[u8]>> {
        let ScriptValue::IntegerNumber(callee_number) = self.slot_cells[callee_slot as usize]
        else {
            return None;
        };
        let function_number = self.resolve_closure(callee_number);
        self.find_numbered_sharing(function_number)
    }

    fn find_numbered_sharing(&self, function_number: i64) -> Option<Rc<[u8]>> {
        let outside_index = usize::try_from(function_number.checked_sub(OUTSIDE_FUNCTION_BASE)?);
        let outside_function = self.outside_function_items.get(outside_index.ok()?)?;
        outside_function.sharing_bytes.clone()
    }

    /// [`CodeInstruction::AskParameter`]: whether it is a reference.
    #[inline(never)]
    fn ask_parameter(
        &mut self,
        callee_slot: u32,
        asked_place: AskedPlace,
        asked_use: AskedUse,
    ) -> Result<bool, InstructionFailure> {
        let Some(sharing_bytes) = self.find_outside_sharing(callee_slot) else {
            return Ok(false);
        };
        let spread_sharing = SpreadSharing::read_bytes(&sharing_bytes);
        let argument_position = match asked_place {
            AskedPlace::PlaceNumber(place_number) => Some(place_number as usize),
            AskedPlace::NamedText(text_index) => {
                spread_sharing.find_position(&self.bytecode_program.text_items[text_index as usize])
            }
            AskedPlace::AnyPlace => None,
        };
        let Some(argument_position) = argument_position else {
            return match asked_place {
                AskedPlace::AnyPlace => Err(refuse_unbuilt(false)),
                _ => Ok(false),
            };
        };
        if !spread_sharing.is_shared(argument_position) {
            return Ok(false);
        }
        let mut message_text = String::new();
        match asked_use {
            AskedUse::GiveAnswer => {}
            AskedUse::RefuseValue => {
                let _ = spread_sharing.write_refusal(argument_position, &mut message_text);
                return Err(InstructionFailure::ThrownError(Box::new(ThrownError {
                    thrown_class: Some(ThrownClass::Error),
                    error_message: message_text,
                    call_frame: None,
                    error_place: None,
                })));
            }
            AskedUse::WarnValue => {
                let _ = spread_sharing.write_warning(argument_position, &mut message_text);
                self.add_message(E_WARNING, message_text);
            }
            AskedUse::RefuseUnbuilt => return Err(refuse_unbuilt(false)),
        }
        Ok(true)
    }

    /// [`Self::refuse_shared_callee`] of a function a call found.
    pub(super) fn refuse_shared_number(
        &mut self,
        function_number: Option<i64>,
    ) -> Result<(), InstructionFailure> {
        let Some(function_number) = function_number else {
            return Ok(());
        };
        let function_number = self.resolve_closure(function_number);
        match self.find_numbered_sharing(function_number) {
            Some(_) => Err(refuse_unbuilt(true)),
            None => Ok(()),
        }
    }

    /// Refuses a function that takes or gives anything by reference, by its
    /// name in lower case, where PHP itself calls it.
    pub(super) fn refuse_shared_callee(
        &mut self,
        lower_name: &[u8],
    ) -> Result<(), InstructionFailure> {
        match self.describe_outside_function(lower_name) {
            Some(_) => Err(refuse_unbuilt(true)),
            None => Ok(()),
        }
    }

    /// [`CodeInstruction::ShareSpread`].
    #[cold]
    #[inline(never)]
    fn share_spread(
        &mut self,
        array_slot: u32,
        source_slot: u32,
        spread_sharing: SpreadSharing<'_>,
    ) -> Result<(), InstructionFailure> {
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
            self.write_array(array_slot, value_array);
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
        let found_element = change_walked(walked_cell, |walked_item| {
            // Safety: the slot has the record of the loop, which goes on.
            unsafe { crate::walk_records::find_next(record_address, walked_item) }
        })?;
        let (shared_value, item_place) = match found_element {
            Ok(found_element) => found_element,
            Err(crate::walk_records::WalkEnd::LastElement) => return Ok(false),
            Err(crate::walk_records::WalkEnd::OtherValue) => {
                let walked_view = view_walked(&self.slot_cells[walked_slot as usize]);
                let warning_text = create_walk_warning(walked_view);
                self.add_walk_warning(warning_text);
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
            None => change_walked(&mut self.slot_cells[walked_slot as usize], settle_last)?,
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
        let walked_cell = &self.slot_cells[walked_slot as usize];
        let ValueView::ArrayItems(array_view) = view_walked(walked_cell) else {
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

/// `copy_or_take` of a reference's value.
pub(super) fn copy_or_take_shared(
    shared_value: &ReferenceValue,
    is_taken: bool,
) -> Result<ScriptValue, InstructionFailure> {
    let held_value = shared_value.find_value();
    if is_taken && held_value.view_array().is_some() {
        let empty_array = ItemValue::create_array(ArrayValue::create_empty());
        take_item(shared_value.swap_value(empty_array))
    } else {
        read_item(held_value)
    }
    .ok_or_else(create_text_failure)
}

/// The reference of a variable, which is made when it has none: `null`
/// is in that of one with no value.
pub(super) fn share_cell(source_cell: &mut ScriptValue) -> Result<ScriptValue, InstructionFailure> {
    if let ScriptValue::SharedValue(shared_value) = source_cell {
        return Ok(ScriptValue::SharedValue(shared_value.clone()));
    }
    let held_value = match source_cell.take_value() {
        ScriptValue::NoValue => ScriptValue::NullValue,
        held_value => held_value,
    };
    let shared_value = create_item(held_value)
        .and_then(ReferenceValue::create_reference)
        .ok_or_else(create_text_failure)?;
    *source_cell = ScriptValue::SharedValue(shared_value.clone());
    Ok(ScriptValue::SharedValue(shared_value))
}

/// What `change_item` gives for the value a `foreach` by reference walks:
/// the variable's, or its reference's.
#[inline(always)]
fn change_walked<ChangeAnswer>(
    walked_cell: &mut ScriptValue,
    change_item: impl FnOnce(&mut ItemValue) -> ChangeAnswer,
) -> Result<ChangeAnswer, InstructionFailure> {
    if let ScriptValue::SharedValue(shared_value) = walked_cell {
        // Safety: nothing else looks at the reference's value meanwhile.
        return Ok(change_item(unsafe { &mut *shared_value.find_value_mut() }));
    }
    #[cfg(not(nphp_runtime))]
    return Ok(change_item(walked_cell));
    // In a compiled program a slot of code from `eval` is no array's
    // element: its value is one while it changes.
    #[cfg(nphp_runtime)]
    {
        let mut walked_item =
            create_item(walked_cell.take_value()).ok_or_else(create_text_failure)?;
        let change_answer = change_item(&mut walked_item);
        *walked_cell = take_item(walked_item).ok_or_else(create_text_failure)?;
        Ok(change_answer)
    }
}

/// The value a `foreach` by reference walks.
fn view_walked(walked_cell: &ScriptValue) -> ValueView<'_> {
    match walked_cell {
        ScriptValue::SharedValue(shared_value) => shared_value.view_value(),
        walked_value => view_argument(walked_value),
    }
}

/// The whole number of a variable that may have a reference, in it or its
/// own (`quick_shared.rs` has interpreter mode's).
#[cfg(nphp_runtime)]
#[inline(always)]
pub(super) fn read_shared_number(slot_cells: &[ScriptValue], shared_slot: u32) -> Option<i64> {
    match slot_cells.get(shared_slot as usize)? {
        ScriptValue::SharedValue(shared_value) => shared_value.find_value().view_integer(),
        ScriptValue::IntegerNumber(own_number) => Some(*own_number),
        _ => None,
    }
}

/// Puts a slot's whole number over the one such a variable has; `false`,
/// with nothing done, for any other values.
#[cfg(nphp_runtime)]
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
            // Safety: nothing else looks at the reference's value meanwhile.
            unsafe { &mut *shared_value.find_value_mut() }.replace_integer(new_number)
        }
        Some(ScriptValue::IntegerNumber(own_number)) => {
            *own_number = new_number;
            true
        }
        _ => false,
    }
}

impl SharedWorld {
    /// What a function code from `eval` declared takes and gives by
    /// reference.
    pub(crate) fn describe_eval_function(&self, lower_name: &[u8]) -> Option<Box<[u8]>> {
        let eval_function = self.eval_functions.find_function(lower_name)?;
        let arrived_program = &eval_function.find_program().script_program;
        describe_sharing(&arrived_program.function_items[eval_function.function_index as usize])
    }
}

pub(super) fn refuse_unbuilt(is_call: bool) -> InstructionFailure {
    InstructionFailure::DescribedFailure(String::from(find_unbuilt_text(is_call)))
}
