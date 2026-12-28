//! The interpreter's side of the paths in `array_paths.rs`: the keys and
//! the value come from its slots, and PHP's messages wait in a list until
//! the instruction is done.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::array_blocks::ArrayKey;
use crate::array_items::{ItemValue, KeyText, create_text_key};
#[cfg(not(nphp_runtime))]
use crate::array_items::{create_item, create_key_text, read_item, take_item};
use crate::array_paths::{PathAction, PathReader, change_path, find_read_item};
#[cfg(nphp_runtime)]
use crate::item_crossing::{create_item, create_key_text, read_item, take_item};
use crate::php_messages::{E_WARNING, NoticeList, ValueNotice};
use crate::script_bytecode::{CodeInstruction, ValueOperand};
use crate::script_value::{ScriptValue, TextValue};
use crate::value_rules::{
    ILLEGAL_KEY_PARTS, OffsetReadKind, OperationFailure, PointerUse, ValueView, find_text_offset,
    warn_other_container, write_missing_key,
};

/// A message that waits to be printed: its level and its text. A level
/// below 0 is the warning of a variable with no value, whose name is known
/// where it is printed ([`find_unset_level`]).
pub type WaitingMessage = (i64, String);

/// The level of the message for the variable in `variable_slot`.
pub fn find_unset_level(variable_slot: u32) -> i64 {
    -1 - i64::from(variable_slot)
}

/// The variable a message of [`find_unset_level`] is about.
pub fn find_unset_slot(message_level: i64) -> Option<usize> {
    (message_level < 0).then_some((-1 - message_level) as usize)
}

/// The values a path reads.
#[derive(Clone, Copy)]
pub struct SlotSource<'value> {
    pub slot_cells: &'value [ScriptValue],
    pub constant_values: &'value [ScriptValue],
    /// The [`CodeInstruction::PathKey`]s of the path.
    pub key_items: &'value [CodeInstruction],
}

impl<'value> SlotSource<'value> {
    /// The value of an operand; the slot of a variable with none.
    #[inline(always)]
    fn find_value(self, value_operand: ValueOperand) -> Result<FoundValue<'value>, u32> {
        Ok(match value_operand {
            ValueOperand::ConstantValue(integer_value) => FoundValue::WholeNumber(integer_value),
            ValueOperand::ConstantItem(constant_index) => {
                FoundValue::HeldValue(&self.constant_values[constant_index as usize])
            }
            ValueOperand::SlotValue(slot_index) => match &self.slot_cells[slot_index as usize] {
                ScriptValue::NoValue => return Err(slot_index),
                slot_value => FoundValue::HeldValue(slot_value),
            },
        })
    }

    #[inline(always)]
    fn find_key(self, key_index: usize) -> Option<ValueOperand> {
        match self.key_items.get(key_index) {
            Some(CodeInstruction::PathKey { key_operand }) => *key_operand,
            _ => None,
        }
    }
}

/// A value where it is.
#[derive(Clone, Copy)]
enum FoundValue<'value> {
    WholeNumber(i64),
    HeldValue(&'value ScriptValue),
}

impl<'value> FoundValue<'value> {
    #[inline(always)]
    fn view_value(self) -> ValueView<'value> {
        match self {
            FoundValue::WholeNumber(integer_value) => ValueView::IntegerNumber(integer_value),
            FoundValue::HeldValue(script_value) => script_value.view_value(),
        }
    }
}

/// Why a change along a path stops the script.
pub enum SlotFailure {
    FailedOperation(OperationFailure),
    /// `next` and the others of this value, which is no array: PHP's trace
    /// shows the call.
    RefusedPointer(PointerUse, ScriptValue),
}

#[cold]
fn fail_memory() -> SlotFailure {
    SlotFailure::FailedOperation(crate::script_memory::find_text_failure())
}

/// What [`change_path`] asks of the interpreter.
struct SlotReader<'value, 'notices> {
    slot_source: SlotSource<'value>,
    stored_operand: Option<ValueOperand>,
    notice_list: &'notices NoticeList,
    message_items: &'notices mut Vec<WaitingMessage>,
    container_slot: u32,
    takes_result: bool,
    result_value: Option<ScriptValue>,
}

impl<'value> SlotReader<'value, '_> {
    /// A value read now: `null`, with PHP's warning, for a variable with
    /// none.
    #[inline(always)]
    fn read_operand(&mut self, value_operand: ValueOperand) -> ValueView<'value> {
        match self.slot_source.find_value(value_operand) {
            Ok(found_value) => found_value.view_value(),
            Err(variable_slot) => {
                self.keep_notices();
                self.message_items
                    .push((find_unset_level(variable_slot), String::new()));
                ValueView::NullValue
            }
        }
    }
}

impl<'value> PathReader<'value> for SlotReader<'value, '_> {
    type PathFailure = SlotFailure;

    #[inline(always)]
    fn find_notices(&self) -> &NoticeList {
        self.notice_list
    }

    #[inline(always)]
    fn keep_notices(&mut self) {
        keep_waiting_notices(self.notice_list, self.message_items);
    }

    fn fail_operation(&mut self, operation_failure: OperationFailure) -> SlotFailure {
        SlotFailure::FailedOperation(operation_failure)
    }

    #[cold]
    fn refuse_pointer(&mut self, pointer_use: PointerUse, given_item: &ItemValue) -> SlotFailure {
        match read_item(given_item) {
            Some(given_value) => SlotFailure::RefusedPointer(pointer_use, given_value),
            None => SlotFailure::FailedOperation(crate::script_memory::find_text_failure()),
        }
    }

    #[inline(always)]
    fn read_key(&mut self, key_index: usize) -> Option<ValueView<'value>> {
        let key_operand = self.slot_source.find_key(key_index)?;
        Some(self.read_operand(key_operand))
    }

    fn create_key_text(&mut self, key_index: usize, key_bytes: &[u8]) -> Option<KeyText> {
        if let Some(key_operand) = self.slot_source.find_key(key_index)
            && let Ok(FoundValue::HeldValue(ScriptValue::TextString(text_value))) =
                self.slot_source.find_value(key_operand)
        {
            return create_key_text(text_value);
        }
        create_text_key(key_bytes)
    }

    #[cold]
    fn warn_missing_key(&mut self, array_key: ArrayKey<'_>) {
        self.message_items
            .push((E_WARNING, describe_missing_key(array_key)));
    }

    fn warn_illegal_key(&mut self, key_bytes: &[u8]) {
        self.message_items
            .push((E_WARNING, describe_illegal_key(key_bytes)));
    }

    fn warn_missing_root(&mut self) {
        self.message_items
            .push((find_unset_level(self.container_slot), String::new()));
    }

    fn view_source(&mut self) -> ValueView<'value> {
        match self.stored_operand {
            Some(stored_operand) => self.read_operand(stored_operand),
            None => ValueView::NullValue,
        }
    }

    #[inline(always)]
    fn copy_source(&mut self) -> Option<ItemValue> {
        let Some(stored_operand) = self.stored_operand else {
            return Some(ItemValue::NULL_VALUE);
        };
        match self.slot_source.find_value(stored_operand) {
            Ok(FoundValue::WholeNumber(integer_value)) => {
                create_item(ScriptValue::IntegerNumber(integer_value))
            }
            Ok(FoundValue::HeldValue(script_value)) => create_item(script_value.clone()),
            Err(_) => {
                self.read_operand(stored_operand);
                Some(ItemValue::NULL_VALUE)
            }
        }
    }

    #[inline(always)]
    fn give_result(&mut self, result_item: &ItemValue) -> Result<(), SlotFailure> {
        if self.takes_result {
            self.result_value = Some(read_item(result_item).ok_or_else(fail_memory)?);
        }
        Ok(())
    }

    fn give_character(&mut self, text_byte: Option<u8>) -> Result<(), SlotFailure> {
        self.result_value = match text_byte {
            _ if !self.takes_result => None,
            None => Some(ScriptValue::NullValue),
            Some(text_byte) => {
                Some(create_character(text_byte).map_err(SlotFailure::FailedOperation)?)
            }
        };
        Ok(())
    }
}

/// A string of one byte.
fn create_character(text_byte: u8) -> Result<ScriptValue, OperationFailure> {
    TextValue::create_joined(&[text_byte], b"")
        .map(ScriptValue::TextString)
        .ok_or_else(crate::script_memory::find_text_failure)
}

#[inline(always)]
fn keep_waiting_notices(notice_list: &NoticeList, message_items: &mut Vec<WaitingMessage>) {
    if notice_list.has_notices() {
        move_notices(notice_list, message_items);
    }
}

#[cold]
#[inline(never)]
fn move_notices(notice_list: &NoticeList, message_items: &mut Vec<WaitingMessage>) {
    for value_notice in notice_list.take_notices() {
        let mut error_message = String::new();
        let _ = value_notice.write_message(&mut error_message);
        message_items.push((value_notice.find_level(), error_message));
    }
}

/// What a path changes, and with what.
pub struct SlotChange {
    pub container_slot: u32,
    pub path_action: PathAction,
    pub stored_operand: Option<ValueOperand>,
    pub takes_result: bool,
}

/// Changes what is at the end of a path from the slot `container_slot`,
/// and gives the value it has, when it is asked for. The slot's value is
/// taken out of it while it changes: nothing else reads it then.
#[cfg_attr(nphp_borrows_lists, inline(never))]
pub fn change_slot_path(
    slot_cells: &mut [ScriptValue],
    (constant_values, key_items): (&[ScriptValue], &[CodeInstruction]),
    slot_change: &SlotChange,
    (notice_list, message_items): (&NoticeList, &mut Vec<WaitingMessage>),
) -> Result<Option<ScriptValue>, SlotFailure> {
    let container_index = slot_change.container_slot as usize;
    let root_value = core::mem::replace(&mut slot_cells[container_index], ScriptValue::NoValue);
    let mut root_item = create_item(root_value).ok_or_else(fail_memory)?;
    let mut slot_reader = SlotReader {
        slot_source: SlotSource {
            slot_cells,
            constant_values,
            key_items,
        },
        stored_operand: slot_change.stored_operand,
        notice_list,
        message_items,
        container_slot: slot_change.container_slot,
        takes_result: slot_change.takes_result,
        result_value: None,
    };
    let change_result = change_path(
        &mut root_item,
        key_items.len(),
        slot_change.path_action,
        &mut slot_reader,
    );
    slot_reader.keep_notices();
    let result_value = slot_reader.result_value;
    slot_cells[container_index] = take_item(root_item).ok_or_else(fail_memory)?;
    change_result.map(|()| result_value)
}

/// `<container>[<key>][<key>]...` with no copy of the arrays between.
/// `container_operand` is a variable or a value.
pub fn read_slot_path(
    slot_source: SlotSource<'_>,
    container_operand: ValueOperand,
    last_kind: OffsetReadKind,
    (notice_list, message_items): (&NoticeList, &mut Vec<WaitingMessage>),
) -> Result<ScriptValue, OperationFailure> {
    let mut current_view = match slot_source.find_value(container_operand) {
        Ok(found_value) => found_value.view_value(),
        Err(variable_slot) => {
            if !last_kind.is_quiet() {
                message_items.push((find_unset_level(variable_slot), String::new()));
            }
            ValueView::NullValue
        }
    };
    let mut found_item: Option<&ItemValue> = None;
    let key_count = slot_source.key_items.len();
    for key_index in 0..key_count {
        let read_kind = if key_index + 1 == key_count {
            last_kind
        } else {
            last_kind.find_outer_kind()
        };
        let key_view = match slot_source.find_key(key_index) {
            Some(key_operand) => match slot_source.find_value(key_operand) {
                Ok(found_value) => found_value.view_value(),
                Err(variable_slot) => {
                    message_items.push((find_unset_level(variable_slot), String::new()));
                    ValueView::NullValue
                }
            },
            None => ValueView::NullValue,
        };
        found_item = None;
        match current_view {
            ValueView::ArrayItems(array_view) => {
                let found_result = find_read_item(array_view, key_view, read_kind, notice_list);
                keep_waiting_notices(notice_list, message_items);
                let (array_key, next_item) = found_result?;
                if next_item.is_none() && !read_kind.is_quiet() {
                    message_items.push((E_WARNING, describe_missing_key(array_key)));
                }
                found_item = next_item;
                current_view = next_item.map_or(ValueView::NullValue, ItemValue::view_value);
            }
            ValueView::TextBytes(text_bytes) => {
                let offset_result = find_text_offset(key_view, read_kind, notice_list);
                keep_waiting_notices(notice_list, message_items);
                let Some(text_offset) = offset_result? else {
                    current_view = ValueView::NullValue;
                    continue;
                };
                if let Some(illegal_key) = text_offset.illegal_key {
                    message_items.push((E_WARNING, describe_illegal_key(illegal_key)));
                }
                let found_byte = text_offset
                    .find_position(text_bytes.len())
                    .and_then(|byte_offset| text_bytes.get(byte_offset))
                    .copied();
                current_view = match found_byte {
                    Some(text_byte) => ValueView::TextBytes(&CHARACTER_ITEMS[text_byte as usize]),
                    None if read_kind.is_quiet() => ValueView::NullValue,
                    None => {
                        notice_list
                            .add_notice(ValueNotice::UninitializedOffset(text_offset.offset_value));
                        keep_waiting_notices(notice_list, message_items);
                        ValueView::TextBytes(b"")
                    }
                };
            }
            other_view => {
                warn_other_container(other_view, read_kind.is_quiet(), notice_list);
                keep_waiting_notices(notice_list, message_items);
                current_view = ValueView::NullValue;
            }
        }
    }
    give_read_value(current_view, found_item, last_kind)
        .ok_or_else(crate::script_memory::find_text_failure)
}

/// The value a read gives: the element itself, once more; of an array,
/// only whether it has elements when that is all that is asked. `None`
/// past a memory limit.
#[inline(always)]
pub fn give_read_value(
    value_view: ValueView<'_>,
    found_item: Option<&ItemValue>,
    read_kind: OffsetReadKind,
) -> Option<ScriptValue> {
    match (value_view, found_item) {
        (ValueView::ArrayItems(array_view), _) if read_kind.is_test() => {
            Some(ScriptValue::BooleanValue(array_view.count_elements() != 0))
        }
        (_, Some(item_value)) => read_item(item_value),
        (ValueView::TextBytes(text_bytes), None) => {
            TextValue::create_joined(text_bytes, b"").map(ScriptValue::TextString)
        }
        _ => Some(ScriptValue::NullValue),
    }
}

/// Every string of one byte.
static CHARACTER_ITEMS: [[u8; 1]; 256] = {
    let mut character_items = [[0; 1]; 256];
    let mut byte_index = 0;
    while byte_index < 256 {
        character_items[byte_index] = [byte_index as u8];
        byte_index += 1;
    }
    character_items
};

/// PHP's warning for a key that only starts with a whole number.
#[cold]
pub fn describe_illegal_key(key_bytes: &[u8]) -> String {
    let (start_text, end_text) = ILLEGAL_KEY_PARTS;
    format!(
        "{start_text}{}{end_text}",
        String::from_utf8_lossy(key_bytes)
    )
}

/// PHP's warning for a key an array doesn't have.
#[cold]
pub fn describe_missing_key(array_key: ArrayKey<'_>) -> String {
    let mut message_bytes = Vec::new();
    write_missing_key(array_key, |added_bytes| {
        message_bytes.extend_from_slice(added_bytes);
    });
    String::from_utf8_lossy(&message_bytes).into_owned()
}
