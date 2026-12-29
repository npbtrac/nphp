//! The usual cases of the steps that make, read and write arrays in
//! interpreter mode (epic 18, #128): keys that are whole numbers or
//! strings, in a variable that holds an array. A step is done whole or not
//! at all: `None` or `false` sends it the general way, which gives PHP's
//! messages and errors. Both of the interpreter's loops run them.

use super::step_slots::StepSlot;
use super::{
    PartOperand, RunInstruction, ScriptValue, TextValue, compare_present_cells, find_character,
    pack_known_parts, view_value, write_character_into,
};
#[cfg(not(nphp_runtime))]
use crate::array_blocks::HeldKey;
use crate::array_blocks::{ArrayKey, ArrayValue, ArrayView, ByteKey, hash_array_key};
use crate::array_items::{ItemValue, KeyText, create_text_key, find_hash_seed};
#[cfg(not(nphp_runtime))]
use crate::array_items::{
    create_item, create_key_text, is_same_key, put_item, read_item, read_key_text, take_item,
};
use crate::array_paths::PathAction;
#[cfg(nphp_runtime)]
use crate::item_crossing::{
    create_item, create_key_text, is_same_key, put_item, read_item, read_key_text, take_item,
};
use crate::php_messages::NoticeList;
use crate::script_bytecode::{CodeInstruction, NO_RESULT_SLOT, StoredOperand, ValueOperand};
use crate::script_program::ScriptConstant;
use crate::script_value::{PackedText, SplitValue};
use crate::value_rules::{
    ArithmeticOperator, CastKind, NumberValue, OffsetReadKind, PointerUse, StepDirection,
    TAKE_INNER_FUNCTION, ValueView, cast_value, compute_plain_numbers, find_text_key,
    is_written_join,
};

/// The interpreter's values: its variables and temporaries, and the
/// constants of the program.
type ConstantValues<'run> = &'run [ScriptValue];

/// Leaves an array being made in its slot, for the general way to go on.
#[cold]
fn keep_array(
    slot_cells: &mut [ScriptValue],
    target_slot: u32,
    array_value: ArrayValue,
    step_index: usize,
) -> usize {
    slot_cells[target_slot as usize].put_array(array_value);
    step_index
}

/// Runs the code with the value of an operand once more, as an array
/// keeps it, or leaves the function with `$missed` for a variable with
/// none. The code is there twice, for a whole number and for the rest: a
/// value put together in memory first, then read whole from there to be
/// written to the array, made the processor wait for it.
macro_rules! with_stored_item {
    (($slot_cells:expr, $constant_values:expr, $operand:expr), $missed:expr, |$item:ident| $code:expr) => {{
        let whole_number = match $operand {
            ValueOperand::ConstantValue(whole_number) => Some(whole_number),
            ValueOperand::SlotValue(stored_slot) => match $slot_cells[stored_slot as usize] {
                ScriptValue::IntegerNumber(whole_number) => Some(whole_number),
                _ => None,
            },
            ValueOperand::ConstantItem(_) => None,
        };
        if let Some(whole_number) = whole_number {
            let $item = ItemValue::create_number(NumberValue::IntegerNumber(whole_number));
            $code
        } else {
            let Some($item) = copy_operand_item($slot_cells, $constant_values, $operand) else {
                return $missed;
            };
            $code
        }
    }};
}

/// [`ArrayValue::add_plain_key`] with the key of an operand.
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn add_plain_item(
    array_value: &mut ArrayValue,
    (slot_cells, constant_values, key_operand): (&[ScriptValue], &[ScriptValue], ValueOperand),
    stored_item: ItemValue,
) -> Result<(), ItemValue> {
    let written_number;
    let key_item = match key_operand {
        ValueOperand::SlotValue(key_slot) => &slot_cells[key_slot as usize],
        ValueOperand::ConstantItem(constant_index) => &constant_values[constant_index as usize],
        ValueOperand::ConstantValue(whole_number) => {
            written_number = ScriptValue::IntegerNumber(whole_number);
            &written_number
        }
    };
    array_value.add_plain_key(key_item, stored_item)
}

/// Code from `eval` in a compiled program has values of another form.
#[cfg(nphp_runtime)]
#[inline(always)]
fn add_plain_item(
    _array_value: &mut ArrayValue,
    _key_place: (&[ScriptValue], &[ScriptValue], ValueOperand),
    stored_item: ItemValue,
) -> Result<(), ItemValue> {
    Err(stored_item)
}

/// Gives a slot a value read from an array, a whole number with no way
/// round through memory, as [`with_stored_item`].
#[inline(always)]
fn write_found_item(
    slot_cells: &mut [ScriptValue],
    target_slot: u32,
    found_result: Result<i64, SplitValue>,
) {
    let target_cell = &mut slot_cells[target_slot as usize];
    match (found_result, target_cell) {
        (Ok(found_number), ScriptValue::IntegerNumber(held_number)) => *held_number = found_number,
        (Ok(found_number), target_cell) => target_cell.put_whole(found_number),
        (Err(found_value), target_cell) => target_cell.write_split(found_value),
    }
}

/// A key written in the script that is a string and no number: the index
/// of its constant, and its hash in this process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct KnownKey {
    constant_index: u32,
    key_hash: u32,
}

impl KnownKey {
    /// The key a constant is, if it is one of these.
    fn create_key(constant_items: &[ScriptConstant], key_operand: ValueOperand) -> Option<Self> {
        let ValueOperand::ConstantItem(constant_index) = key_operand else {
            return None;
        };
        let ScriptConstant::TextBytes(key_bytes) = constant_items.get(constant_index as usize)?
        else {
            return None;
        };
        let array_key @ ArrayKey::TextKey(_) = find_text_key(key_bytes) else {
            return None;
        };
        Some(KnownKey {
            constant_index,
            key_hash: hash_array_key(find_hash_seed(), array_key),
        })
    }

    /// The instruction [`read_known_item`] stands for.
    pub(super) fn create_read(
        self,
        target_slot: u32,
        container_slot: u32,
        read_kind: OffsetReadKind,
    ) -> CodeInstruction {
        CodeInstruction::ReadOffset {
            target_slot,
            container_operand: ValueOperand::SlotValue(container_slot),
            key_operand: ValueOperand::ConstantItem(self.constant_index),
            read_kind,
            is_compared: false,
        }
    }

    /// The instruction [`write_known_item`] stands for.
    pub(super) fn create_write(
        self,
        container_slot: u32,
        stored_operand: StoredOperand,
        is_moved: bool,
    ) -> CodeInstruction {
        CodeInstruction::WriteOffset {
            result_slot: NO_RESULT_SLOT,
            container_slot,
            key_operand: ValueOperand::ConstantItem(self.constant_index),
            stored_operand,
            is_moved,
        }
    }

    /// Its place in an array.
    #[inline(always)]
    fn find_place(
        self,
        constant_values: ConstantValues<'_>,
        array_view: ArrayView<'_>,
    ) -> Option<usize> {
        let ScriptValue::TextString(key_text) = &constant_values[self.constant_index as usize]
        else {
            return None;
        };
        // An array of a compiled program keeps strings of its own.
        let known_word = find_known_text(key_text);
        let is_same_text = |held_text: &KeyText| Some(held_text.read_word()) == known_word;
        array_view.find_known_place(self.key_hash, is_same_text, || key_text.find_bytes())
    }
}

/// The string of a key written in the script as an array may keep it: an
/// array of interpreter mode keeps that very string, or a short key
/// itself.
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn find_known_text(key_text: &TextValue) -> Option<u64> {
    Some(KeyText::find_word(key_text))
}

/// An array of a compiled program keeps strings of its own, or a short
/// key itself.
#[cfg(nphp_runtime)]
#[inline(always)]
fn find_known_text(key_text: &TextValue) -> Option<u64> {
    match key_text.pack_word() {
        0 => None,
        key_word => Some(key_word),
    }
}

/// A key of a path as [`read_path_quickly`] and [`change_path_quickly`]
/// take it: read from its step once, when the loop of numbers is made.
/// One form for every key, so that a path's keys are told apart by two
/// tests and no table of jumps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct QuickKey {
    key_kind: QuickKind,
    /// The slot whose whole number is the key, or [`NO_KEY_SLOT`].
    key_slot: StepSlot,
    /// The constant of a string written in the script.
    constant_index: u32,
    /// The whole number written in the script, or the hash of the string.
    key_number: i64,
}

/// What a [`QuickKey`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuickKind {
    /// A whole number, written or in a slot.
    WholeNumber,
    /// A string written in the script that is no number.
    KnownText,
    /// `[]`.
    NextPlace,
}

/// [`QuickKey::key_slot`] of a key that is in no slot.
const NO_KEY_SLOT: StepSlot = StepSlot::NO_SLOT;

/// A key of a path with its slot read.
#[derive(Clone, Copy)]
enum ReadKey<'key> {
    WholeNumber(i64),
    KnownText(&'key TextValue, u32),
    NextPlace,
}

impl QuickKey {
    /// The key a step of a path has, when it is one of these.
    pub(super) fn create_key(path_step: &RunInstruction) -> Option<QuickKey> {
        let plain_key = QuickKey {
            key_kind: QuickKind::WholeNumber,
            key_slot: NO_KEY_SLOT,
            constant_index: 0,
            key_number: 0,
        };
        match *path_step {
            RunInstruction::GeneralStep(CodeInstruction::PathKey { key_operand }) => {
                match key_operand {
                    None => Some(QuickKey {
                        key_kind: QuickKind::NextPlace,
                        ..plain_key
                    }),
                    Some(ValueOperand::SlotValue(key_slot)) => StepSlot::create_slot(key_slot)
                        .filter(|&key_slot| key_slot != NO_KEY_SLOT)
                        .map(|key_slot| QuickKey {
                            key_slot,
                            ..plain_key
                        }),
                    Some(ValueOperand::ConstantValue(key_number)) => Some(QuickKey {
                        key_number,
                        ..plain_key
                    }),
                    Some(ValueOperand::ConstantItem(_)) => None,
                }
            }
            RunInstruction::KnownPathKey(known_key) => Some(QuickKey {
                key_kind: QuickKind::KnownText,
                constant_index: known_key.constant_index,
                key_number: i64::from(known_key.key_hash),
                ..plain_key
            }),
            _ => None,
        }
    }

    /// Whether the key is the same element's each time it is read, and
    /// is not read from `changed_slot`: `[]` is another place each time.
    pub(super) fn names_element(self, changed_slot: StepSlot) -> bool {
        self.key_kind != QuickKind::NextPlace
            && (self.key_slot == NO_KEY_SLOT || self.key_slot != changed_slot)
    }

    /// The slot that has the key; `None` for a key written in the script.
    #[inline(always)]
    pub(super) fn find_key_slot(self) -> Option<StepSlot> {
        (self.key_slot != NO_KEY_SLOT).then_some(self.key_slot)
    }

    /// The key with its slot read; `None` for a slot that holds no whole
    /// number.
    #[inline(always)]
    fn read_key<'key>(
        self,
        slot_cells: &[ScriptValue],
        constant_values: ConstantValues<'key>,
    ) -> Option<ReadKey<'key>> {
        if self.key_kind == QuickKind::WholeNumber {
            if self.key_slot == NO_KEY_SLOT {
                return Some(ReadKey::WholeNumber(self.key_number));
            }
            return match slot_cells.get(usize::from(self.key_slot)) {
                Some(&ScriptValue::IntegerNumber(key_number)) => {
                    Some(ReadKey::WholeNumber(key_number))
                }
                _ => None,
            };
        }
        if self.key_kind == QuickKind::NextPlace {
            return Some(ReadKey::NextPlace);
        }
        match constant_values.get(self.constant_index as usize) {
            Some(ScriptValue::TextString(key_text)) => {
                Some(ReadKey::KnownText(key_text, self.key_number as u32))
            }
            _ => None,
        }
    }
}

impl<'key> ReadKey<'key> {
    /// The value this key has in an array, `Some(None)` when it has none;
    /// `None` for `[]`.
    #[inline(always)]
    fn find_item<'array>(self, array_view: ArrayView<'array>) -> Option<Option<&'array ItemValue>> {
        match self {
            ReadKey::WholeNumber(key_number) => Some(array_view.find_number_item(key_number)),
            ReadKey::KnownText(key_text, key_hash) => Some(array_view.find_text_item(
                key_hash,
                find_known_text(key_text),
                (key_text, TextValue::find_bytes),
            )),
            ReadKey::NextPlace => None,
        }
    }

    /// The value this key has in an array nothing else uses, to change;
    /// the array back when it has none, when something else uses the
    /// array, and for `[]`.
    #[inline(always)]
    fn find_item_mut(
        self,
        array_value: &mut ArrayValue,
    ) -> Result<&mut ItemValue, &mut ArrayValue> {
        match self {
            ReadKey::WholeNumber(key_number) => array_value.find_number_item_mut(key_number),
            ReadKey::KnownText(key_text, key_hash) => array_value.find_text_item_mut(
                key_hash,
                find_known_text(key_text),
                (key_text, TextValue::find_bytes),
            ),
            ReadKey::NextPlace => Err(array_value),
        }
    }

    /// Adds the element of this key, which an array nothing else uses
    /// doesn't have: `false` when it can't be.
    #[inline(always)]
    fn insert_item(self, array_value: &mut ArrayValue, item_value: ItemValue) -> bool {
        match self {
            ReadKey::NextPlace => array_value.append_item(item_value).is_ok(),
            ReadKey::WholeNumber(key_number) => array_value
                .insert_item(ArrayKey::WholeNumber(key_number), None, item_value)
                .is_ok(),
            ReadKey::KnownText(key_text, _) => array_value
                .insert_item(
                    ArrayKey::TextKey(key_text.find_bytes()),
                    create_key_text(key_text),
                    item_value,
                )
                .is_ok(),
        }
    }

    /// `unset` of this key's element in an array nothing else uses.
    #[inline(always)]
    fn remove_item(self, array_value: &mut ArrayValue) -> bool {
        match self {
            ReadKey::WholeNumber(key_number) => array_value
                .remove_item(ArrayKey::WholeNumber(key_number))
                .is_ok(),
            ReadKey::KnownText(key_text, _) => array_value
                .remove_item(ArrayKey::TextKey(key_text.find_bytes()))
                .is_ok(),
            ReadKey::NextPlace => false,
        }
    }

    /// The array of this key's element alone.
    #[inline(always)]
    fn create_array(self, item_value: ItemValue) -> Option<ArrayValue> {
        match self {
            ReadKey::NextPlace => ArrayValue::create_with_number(0, item_value),
            ReadKey::WholeNumber(key_number) => {
                ArrayValue::create_with_number(key_number, item_value)
            }
            ReadKey::KnownText(key_text, key_hash) => match take_kept_array(key_text, item_value) {
                Ok(kept_array) => Some(kept_array),
                Err(item_value) => ArrayValue::create_with_text(
                    (key_text.find_bytes(), key_hash),
                    create_key_text(key_text)?,
                    item_value,
                ),
            },
        }
    }
}

/// [`ArrayValue::create_from_kept`], where a key's string is the one an
/// array holds: in nphp itself.
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn take_kept_array(key_text: &TextValue, item_value: ItemValue) -> Result<ArrayValue, ItemValue> {
    ArrayValue::create_from_kept(KeyText::find_word(key_text), item_value)
}

/// In a compiled program's runtime a key's string is of another kind
/// than the one a step holds: none is taken.
#[cfg(nphp_runtime)]
#[inline(always)]
fn take_kept_array(_: &TextValue, item_value: ItemValue) -> Result<ArrayValue, ItemValue> {
    Err(item_value)
}

/// `target = $container[<key>]...[<key>]` with the keys as the loop of
/// numbers keeps them (`read_key` gives the key of a step): `false`, with
/// nothing done, where [`read_path_at`] is to look.
#[inline(always)]
pub(super) fn read_path_quickly<KeyStep>(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    (key_steps, read_key): (&[KeyStep], impl Fn(&KeyStep) -> Option<QuickKey>),
    (target_slot, container_slot, read_kind): (StepSlot, StepSlot, OffsetReadKind),
) -> bool {
    let Some(ScriptValue::ArrayItems(root_array)) = slot_cells.get(usize::from(container_slot))
    else {
        return false;
    };
    let Some((last_step, inner_steps)) = key_steps.split_last() else {
        return false;
    };
    let mut array_view = Some(root_array.find_view());
    for key_step in inner_steps {
        let Some(outer_view) = array_view else {
            break;
        };
        let Some(key_item) = read_key(key_step)
            .and_then(|key| key.read_key(slot_cells, constant_values))
            .and_then(|key| key.find_item(outer_view))
        else {
            return false;
        };
        array_view = match key_item {
            Some(inner_item) => match inner_item.view_array() {
                Some(inner_view) => Some(inner_view),
                None => return false,
            },
            // `isset`, `empty` and `??` of what is in an array that is
            // not there: nothing, as of an element that is not.
            None if read_kind.is_quiet() => None,
            None => return false,
        };
    }
    let found_item = match array_view {
        Some(last_view) => {
            match read_key(last_step)
                .and_then(|key| key.read_key(slot_cells, constant_values))
                .and_then(|key| key.find_item(last_view))
            {
                Some(found_item) => found_item,
                None => return false,
            }
        }
        None => None,
    };
    let Some(found_value) = give_found_item(found_item, read_kind) else {
        return false;
    };
    write_found_item(slot_cells, u32::from(target_slot), found_value);
    true
}

/// `$container[<key>]...[<key>] = <stored>`, `+=` and the like on a
/// number there, and `unset` of it, with the keys as the loop of numbers
/// keeps them: for a path whose arrays are each used by nothing else, so
/// that nothing is copied on the way; the arrays that `= <stored>` finds
/// missing are made with it. `false`, with nothing done, where
/// [`change_path_at`] is to look.
#[inline(always)]
pub(super) fn change_path_quickly<KeyStep>(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    (key_steps, read_key): (&[KeyStep], impl Fn(&KeyStep) -> Option<QuickKey> + Copy),
    (container_slot, path_action): (StepSlot, PathAction),
    (stored_operand, is_moved): (StoredOperand, bool),
) -> bool {
    let container_index = usize::from(container_slot);
    let is_done = match slot_cells.get_mut(container_index) {
        Some(container_cell @ ScriptValue::ArrayItems(_)) => {
            // The array is out of its slot while its path is walked, so
            // the keys and the value are read from the slots as they
            // come; a path that uses the array itself finds no value
            // there, and goes the general way.
            let ScriptValue::ArrayItems(mut root_array) = container_cell.take_value() else {
                return false;
            };
            let is_done = change_own_path(
                slot_cells,
                constant_values,
                &mut root_array,
                (key_steps, read_key),
                (path_action, stored_operand),
            );
            if let Some(container_cell) = slot_cells.get_mut(container_index) {
                // The slot holds no value: nothing to let go of.
                core::mem::forget(core::mem::replace(
                    container_cell,
                    ScriptValue::ArrayItems(root_array),
                ));
            }
            is_done
        }
        // A variable with no value yet: its arrays are made, the
        // innermost first.
        Some(ScriptValue::NoValue | ScriptValue::NullValue)
            if path_action == PathAction::StoreValue =>
        {
            let Some(root_array) = create_path_array(
                slot_cells,
                constant_values,
                (key_steps, read_key),
                stored_operand,
            ) else {
                return false;
            };
            match slot_cells.get_mut(container_index) {
                Some(container_cell) => *container_cell = ScriptValue::ArrayItems(root_array),
                None => return false,
            }
            true
        }
        _ => false,
    };
    if is_done && stored_operand != StoredOperand::NO_VALUE {
        release_moved(slot_cells, (stored_operand.find_operand(), is_moved));
    }
    is_done
}

/// `$container[<key>]...[<key>] += <stored>` where the element is there
/// and holds a whole number, as the stored value is one, in arrays that
/// are each used by nothing else: the number the element held before.
/// `None`, with nothing done, for anything else.
#[inline(always)]
pub(super) fn add_path_number<KeyStep>(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    (key_steps, read_key): (&[KeyStep], impl Fn(&KeyStep) -> Option<QuickKey> + Copy),
    (container_slot, stored_operand): (StepSlot, StoredOperand),
) -> Option<i64> {
    let container_index = usize::from(container_slot);
    let container_cell @ ScriptValue::ArrayItems(_) = slot_cells.get_mut(container_index)? else {
        return None;
    };
    // Out of its slot while its path is walked, as in
    // [`change_path_quickly`].
    let ScriptValue::ArrayItems(mut root_array) = container_cell.take_value() else {
        return None;
    };
    let held_number = add_own_number(
        slot_cells,
        constant_values,
        &mut root_array,
        (key_steps, read_key),
        stored_operand,
    );
    if let Some(container_cell) = slot_cells.get_mut(container_index) {
        // The slot holds no value: nothing to let go of.
        core::mem::forget(core::mem::replace(
            container_cell,
            ScriptValue::ArrayItems(root_array),
        ));
    }
    held_number
}

/// [`add_path_number`] in the array of the path's variable.
#[inline(always)]
fn add_own_number<KeyStep>(
    slot_cells: &[ScriptValue],
    constant_values: ConstantValues<'_>,
    root_array: &mut ArrayValue,
    (key_steps, read_key): (&[KeyStep], impl Fn(&KeyStep) -> Option<QuickKey> + Copy),
    stored_operand: StoredOperand,
) -> Option<i64> {
    if stored_operand == StoredOperand::NO_VALUE {
        return None;
    }
    let Some(NumberValue::IntegerNumber(added_number)) =
        read_operand_number(slot_cells, constant_values, stored_operand.find_operand())
    else {
        return None;
    };
    let (last_step, inner_steps) = key_steps.split_last()?;
    let mut current_array = root_array;
    for key_step in inner_steps {
        let held_item = read_key(key_step)?
            .read_key(slot_cells, constant_values)?
            .find_item_mut(current_array)
            .ok()?;
        current_array = held_item.find_array_mut()?;
    }
    let held_item = read_key(last_step)?
        .read_key(slot_cells, constant_values)?
        .find_item_mut(current_array)
        .ok()?;
    let ValueView::IntegerNumber(held_number) = held_item.view_value() else {
        return None;
    };
    let new_number = held_number.checked_add(added_number)?;
    held_item.write_over(ItemValue::create_number(NumberValue::IntegerNumber(
        new_number,
    )));
    Some(held_number)
}

/// [`change_path_quickly`] in the array of the path's variable.
#[inline(always)]
fn change_own_path<KeyStep>(
    slot_cells: &[ScriptValue],
    constant_values: ConstantValues<'_>,
    root_array: &mut ArrayValue,
    (key_steps, read_key): (&[KeyStep], impl Fn(&KeyStep) -> Option<QuickKey> + Copy),
    (path_action, stored_operand): (PathAction, StoredOperand),
) -> bool {
    let Some((last_step, inner_steps)) = key_steps.split_last() else {
        return false;
    };
    let mut current_array = root_array;
    for (key_index, key_step) in inner_steps.iter().enumerate() {
        let Some(quick_key) =
            read_key(key_step).and_then(|key| key.read_key(slot_cells, constant_values))
        else {
            return false;
        };
        match quick_key.find_item_mut(current_array) {
            Ok(held_item) => match held_item.find_array_mut() {
                Some(inner_array) => current_array = inner_array,
                None => return false,
            },
            // No element there: the arrays from here on are made, the
            // innermost first, and the outermost is added.
            Err(outer_array) => {
                if path_action != PathAction::StoreValue || !outer_array.is_unshared() {
                    return false;
                }
                let later_steps = &key_steps[key_index + 1..];
                let inner_item = if later_steps.is_empty() {
                    copy_stored_item(slot_cells, constant_values, stored_operand)
                } else {
                    create_path_array(
                        slot_cells,
                        constant_values,
                        (later_steps, read_key),
                        stored_operand,
                    )
                    .map(ItemValue::create_array)
                };
                let Some(inner_item) = inner_item else {
                    return false;
                };
                return quick_key.insert_item(outer_array, inner_item);
            }
        }
    }
    let Some(last_key) =
        read_key(last_step).and_then(|key| key.read_key(slot_cells, constant_values))
    else {
        return false;
    };
    match path_action {
        PathAction::StoreValue => {
            let Some(stored_item) = copy_stored_item(slot_cells, constant_values, stored_operand)
            else {
                return false;
            };
            match last_key.find_item_mut(current_array) {
                Ok(held_item) => {
                    held_item.write_over(stored_item);
                    true
                }
                Err(last_array) => {
                    last_array.is_unshared() && last_key.insert_item(last_array, stored_item)
                }
            }
        }
        PathAction::RemoveItem => {
            current_array.is_unshared() && last_key.remove_item(current_array)
        }
        // An array's own pointer is moved the long way.
        PathAction::MovePointer(_) | PathAction::TakeReference | PathAction::StoreReference => {
            false
        }
        PathAction::ComputeNumber(_) | PathAction::StepValue { .. } => {
            let source_view = match path_action {
                PathAction::ComputeNumber(_) if stored_operand != StoredOperand::NO_VALUE => {
                    match read_operand_number(
                        slot_cells,
                        constant_values,
                        stored_operand.find_operand(),
                    ) {
                        Some(NumberValue::IntegerNumber(whole_number)) => {
                            ValueView::IntegerNumber(whole_number)
                        }
                        Some(NumberValue::FloatNumber(float_number)) => {
                            ValueView::FloatNumber(float_number)
                        }
                        None => return false,
                    }
                }
                PathAction::ComputeNumber(_) => return false,
                _ => ValueView::NullValue,
            };
            match last_key.find_item_mut(current_array) {
                Ok(held_item) => {
                    // Two whole numbers added, the most usual of these.
                    if let (
                        PathAction::ComputeNumber(ArithmeticOperator::AddOperator),
                        ValueView::IntegerNumber(held_number),
                        ValueView::IntegerNumber(added_number),
                    ) = (path_action, held_item.view_value(), source_view)
                        && let Some(new_number) = held_number.checked_add(added_number)
                    {
                        held_item.write_over(ItemValue::create_number(NumberValue::IntegerNumber(
                            new_number,
                        )));
                        return true;
                    }
                    change_item_quickly(held_item, path_action, source_view, false).is_some()
                }
                Err(_) => false,
            }
        }
        PathAction::JoinText => false,
    }
}

/// What `= <stored>` writes: a copy of the operand's value, null for no
/// operand; `None` for a variable with no value, which has a warning.
#[inline(always)]
fn copy_stored_item(
    slot_cells: &[ScriptValue],
    constant_values: ConstantValues<'_>,
    stored_operand: StoredOperand,
) -> Option<ItemValue> {
    if stored_operand == StoredOperand::NO_VALUE {
        return Some(ItemValue::NULL_VALUE);
    }
    copy_operand_item(slot_cells, constant_values, stored_operand.find_operand())
}

/// Gives a slot what a read finds of the element a step just wrote, from
/// the value that was written, with no look at the array: `false`, with
/// nothing done, for a variable with no value.
#[inline(never)]
pub(super) fn give_written_item(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    stored_operand: StoredOperand,
    (target_slot, read_kind): (StepSlot, OffsetReadKind),
) -> bool {
    let Some(stored_item) = copy_stored_item(slot_cells, constant_values, stored_operand) else {
        return false;
    };
    let Some(found_value) = give_found_item(Some(&stored_item), read_kind) else {
        return false;
    };
    write_found_item(slot_cells, u32::from(target_slot), found_value);
    true
}

/// The value `= <stored>` gives the first of these keys when no array of
/// its path is there yet: each array made with its one element, the
/// innermost first, around what is stored. `None`, with nothing kept, for
/// a key or a value that is to go the general way, and past a memory
/// limit. Its array alone, not the value that holds it: one pointer is
/// given back in a register.
#[inline(never)]
fn create_path_array<KeyStep>(
    slot_cells: &[ScriptValue],
    constant_values: ConstantValues<'_>,
    (key_steps, read_key): (&[KeyStep], impl Fn(&KeyStep) -> Option<QuickKey>),
    stored_operand: StoredOperand,
) -> Option<ArrayValue> {
    let (last_step, outer_steps) = key_steps.split_last()?;
    let stored_item = copy_stored_item(slot_cells, constant_values, stored_operand)?;
    let mut inner_array = read_key(last_step)?
        .read_key(slot_cells, constant_values)?
        .create_array(stored_item)?;
    for key_step in outer_steps.iter().rev() {
        inner_array = read_key(key_step)?
            .read_key(slot_cells, constant_values)?
            .create_array(ItemValue::create_array(inner_array))?;
    }
    Some(inner_array)
}

/// The number an operand is; `None` for any other value.
#[inline(always)]
fn read_operand_number(
    slot_cells: &[ScriptValue],
    constant_values: ConstantValues<'_>,
    source_operand: ValueOperand,
) -> Option<NumberValue> {
    let source_value = match source_operand {
        ValueOperand::ConstantValue(whole_number) => {
            return Some(NumberValue::IntegerNumber(whole_number));
        }
        ValueOperand::SlotValue(source_slot) => slot_cells.get(source_slot as usize)?,
        ValueOperand::ConstantItem(constant_index) => {
            constant_values.get(constant_index as usize)?
        }
    };
    match *source_value {
        ScriptValue::IntegerNumber(whole_number) => Some(NumberValue::IntegerNumber(whole_number)),
        ScriptValue::FloatNumber(float_number) => Some(NumberValue::FloatNumber(float_number)),
        _ => None,
    }
}

/// Gives the steps on one element their own form where their key is known.
pub(super) fn add_known_keys(
    run_instruction_items: &mut [RunInstruction],
    constant_items: &[ScriptConstant],
) {
    for run_instruction in run_instruction_items {
        let code_instruction = match *run_instruction {
            RunInstruction::ItemStep(code_instruction) => code_instruction,
            RunInstruction::GeneralStep(CodeInstruction::PathKey {
                key_operand: Some(key_operand),
            }) => {
                if let Some(known_key) = KnownKey::create_key(constant_items, key_operand) {
                    *run_instruction = RunInstruction::KnownPathKey(known_key);
                }
                continue;
            }
            _ => continue,
        };
        *run_instruction = match code_instruction {
            CodeInstruction::ReadOffset {
                target_slot,
                container_operand: ValueOperand::SlotValue(container_slot),
                key_operand,
                read_kind,
                ..
            } if let Some(known_key) = KnownKey::create_key(constant_items, key_operand) => {
                RunInstruction::ReadKnownItem {
                    target_slot,
                    container_slot,
                    known_key,
                    read_kind,
                }
            }
            CodeInstruction::WriteOffset {
                result_slot: NO_RESULT_SLOT,
                container_slot,
                key_operand,
                stored_operand,
                is_moved,
            } if let Some(known_key) = KnownKey::create_key(constant_items, key_operand) => {
                RunInstruction::WriteKnownItem {
                    container_slot,
                    known_key,
                    stored_operand,
                    is_moved,
                }
            }
            CodeInstruction::CountItems {
                target_slot,
                source_operand: ValueOperand::SlotValue(source_slot),
                is_moved: false,
                ..
            } => RunInstruction::CountSlot {
                target_slot,
                source_slot,
            },
            _ => continue,
        };
    }
}

/// [`RunInstruction::ReadKnownItem`]: `false`, with nothing done, for what
/// is not a usual case.
#[inline(never)]
pub(super) fn read_known_item(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    [target_slot, container_slot]: [u32; 2],
    (known_key, read_kind): (KnownKey, OffsetReadKind),
) -> bool {
    let (Some(ScriptValue::ArrayItems(array_value)), Some(ScriptValue::TextString(key_text))) = (
        slot_cells.get(container_slot as usize),
        constant_values.get(known_key.constant_index as usize),
    ) else {
        return false;
    };
    // The key is looked for where it was last found, once.
    let found_item = array_value.find_view().find_text_item(
        known_key.key_hash,
        find_known_text(key_text),
        (key_text, TextValue::find_bytes),
    );
    let Some(found_value) = give_found_item(found_item, read_kind) else {
        return false;
    };
    write_found_item(slot_cells, target_slot, found_value);
    true
}

/// `target = $container[<parts joined>]` where the key is short and nothing
/// else reads it: the element is looked for by the key's bytes, and no
/// string is made. `false`, with nothing done, for what is not a usual
/// case: the parts are then joined and the element read as two steps.
#[inline(never)]
pub(super) fn read_joined_item(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    part_items: &[PartOperand],
    ([target_slot, container_slot], read_kind): ([StepSlot; 2], OffsetReadKind),
) -> bool {
    // No string is a key of a list, nor of a table known to have whole
    // numbers as its keys: a key that starts with a letter is not put
    // together to be looked for there.
    if let Some(ScriptValue::ArrayItems(array_value)) = slot_cells.get(usize::from(container_slot))
        && array_value.find_view().lacks_text_keys()
        && starts_text_key(slot_cells, constant_values, part_items)
    {
        let Some(found_value) = give_found_item(None, read_kind) else {
            return false;
        };
        write_found_item(slot_cells, u32::from(target_slot), found_value);
        return true;
    }
    let Some(packed_text) = pack_known_parts(slot_cells, constant_values, part_items) else {
        return false;
    };
    let Some(ScriptValue::ArrayItems(array_value)) = slot_cells.get(usize::from(container_slot))
    else {
        return false;
    };
    let array_view = array_value.find_view();
    let found_item = match packed_text.find_key_word() {
        Some(key_word) => array_view.find_word_quickly(key_word),
        None => find_packed_place(array_view, packed_text)
            .and_then(|place_index| array_view.find_place_value(place_index)),
    };
    let Some(found_value) = give_found_item(found_item, read_kind) else {
        return false;
    };
    write_found_item(slot_cells, u32::from(target_slot), found_value);
    true
}

/// The place of a key put together from its parts.
#[inline(never)]
fn find_packed_place(array_view: ArrayView<'_>, packed_text: PackedText) -> Option<usize> {
    let (packed_bytes, key_length) = packed_text.read_bytes();
    array_view.find_key_place(find_text_key(packed_bytes.get(..key_length)?))
}

/// `$container[<parts joined>] = $stored` over an element that is there, in
/// an array nothing else uses, as [`read_joined_item`]: the key is not made
/// a string. `false`, with nothing done, for anything else.
#[cfg(not(nphp_runtime))]
#[inline(never)]
pub(super) fn write_joined_item(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    part_items: &[PartOperand],
    (container_slot, stored_slot, is_moved): (StepSlot, u32, bool),
) -> bool {
    let container_place = usize::from(container_slot);
    let Some(ScriptValue::ArrayItems(array_value)) = slot_cells.get(container_place) else {
        return false;
    };
    let array_view = array_value.find_view();
    if !array_value.is_unshared() || array_view.lacks_text_keys() {
        return false;
    }
    let Some(packed_text) = pack_known_parts(slot_cells, constant_values, part_items) else {
        return false;
    };
    let found_place = match packed_text.find_key_word() {
        Some(key_word) => array_view.find_quick_word(key_word),
        None => find_packed_place(array_view, packed_text),
    };
    let Some(item_place) = found_place else {
        return false;
    };
    // The array itself as its own element is the general way's.
    let Ok([ScriptValue::ArrayItems(array_value), stored_value]) =
        slot_cells.get_disjoint_mut([container_place, stored_slot as usize])
    else {
        return false;
    };
    if matches!(stored_value, ScriptValue::NoValue) {
        return false;
    }
    write_stored_value(
        array_value.find_place_mut(item_place),
        stored_value,
        is_moved,
    );
    true
}

/// Code from `eval` in a compiled program writes the general way.
#[cfg(nphp_runtime)]
#[inline(always)]
pub(super) fn write_joined_item(
    _slot_cells: &mut [ScriptValue],
    _constant_values: ConstantValues<'_>,
    _part_items: &[PartOperand],
    _write_place: (StepSlot, u32, bool),
) -> bool {
    false
}

/// Writes a slot's value over an element. A temporary string takes the
/// place of a short one, which waits in the temporary slot, as in
/// [`swap_moved_text`].
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn write_stored_value(held_item: &mut ScriptValue, stored_value: &mut ScriptValue, is_moved: bool) {
    match (&*held_item, &*stored_value) {
        (_, &ScriptValue::IntegerNumber(stored_number)) => {
            held_item.write_over(ScriptValue::IntegerNumber(stored_number));
        }
        (ScriptValue::TextString(held_text), ScriptValue::TextString(_))
            if is_moved && held_text.is_short_text() =>
        {
            core::mem::swap(held_item, stored_value);
        }
        _ => held_item.write_over(take_stored_value(stored_value, is_moved)),
    }
}

/// Whether these parts, joined, are a key that is a string and no whole
/// number, whatever comes after the first: strings and whole numbers,
/// the first a string that starts with neither a digit nor `-`. `false`
/// says nothing of the key.
#[inline(always)]
fn starts_text_key(
    slot_cells: &[ScriptValue],
    constant_values: ConstantValues<'_>,
    part_items: &[PartOperand],
) -> bool {
    let mut is_started = false;
    for part_operand in part_items {
        let part_value = match part_operand.find_slot() {
            Some(slot_index) => slot_cells.get(slot_index as usize),
            None => constant_values.get(part_operand.find_constant_index()),
        };
        match part_value {
            Some(ScriptValue::TextString(part_text)) if !is_started => {
                match part_text.find_bytes().first() {
                    None | Some(b'0'..=b'9' | b'-') => return false,
                    Some(_) => is_started = true,
                }
            }
            Some(ScriptValue::TextString(_) | ScriptValue::IntegerNumber(_)) if is_started => {}
            _ => return false,
        }
    }
    is_started
}

/// [`RunInstruction::WriteKnownItem`], as [`read_known_item`].
#[inline(never)]
pub(super) fn write_known_item(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    (container_slot, known_key): (u32, KnownKey),
    (stored_operand, is_moved): (StoredOperand, bool),
) -> bool {
    if !matches!(
        slot_cells[container_slot as usize],
        ScriptValue::ArrayItems(_)
    ) {
        return false;
    }
    let stored_operand = stored_operand.find_operand();
    if is_moved
        && let ValueOperand::SlotValue(stored_slot) = stored_operand
        && swap_moved_text(
            slot_cells,
            (container_slot, stored_slot),
            |_, array_view| known_key.find_place(constant_values, array_view),
        )
    {
        return true;
    }
    let write_result = with_stored_item!(
        (slot_cells, constant_values, stored_operand),
        false,
        |stored_item| {
            let ScriptValue::ArrayItems(array_value) = &mut slot_cells[container_slot as usize]
            else {
                return false;
            };
            match known_key.find_place(constant_values, array_value.find_view()) {
                Some(item_place) => array_value.replace_item(item_place, stored_item),
                None => {
                    let ScriptValue::TextString(key_text) =
                        &constant_values[known_key.constant_index as usize]
                    else {
                        return false;
                    };
                    array_value
                        .insert_item(
                            ArrayKey::TextKey(key_text.find_bytes()),
                            create_key_text(key_text),
                            stored_item,
                        )
                        .map(|_| ())
                }
            }
        }
    );
    if write_result.is_err() {
        return false;
    }
    release_moved(slot_cells, (stored_operand, is_moved));
    true
}

/// `$container[<key>] = <stored>` where the key is a variable or a whole
/// number written in the script, and the container an array: as
/// [`write_known_item`].
#[inline(never)]
pub(super) fn write_keyed_item(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    (container_slot, key_operand): (u32, ValueOperand),
    (stored_operand, is_moved): (StoredOperand, bool),
) -> bool {
    let stored_operand = stored_operand.find_operand();
    #[cfg(not(nphp_runtime))]
    if let (ValueOperand::SlotValue(key_slot), ValueOperand::SlotValue(stored_slot)) =
        (key_operand, stored_operand)
        && write_held_text(
            slot_cells,
            (container_slot, key_slot),
            stored_slot,
            is_moved,
        )
    {
        return true;
    }
    // Apart from the write below: with the two in one function, the
    // value written was put together in memory first again.
    if is_moved
        && let ValueOperand::SlotValue(stored_slot) = stored_operand
        && swap_keyed_text(
            slot_cells,
            constant_values,
            (container_slot, key_operand),
            stored_slot,
        )
    {
        return true;
    }
    write_item_at(
        slot_cells,
        constant_values,
        (container_slot, key_operand),
        (stored_operand, is_moved),
    )
}

/// `$container[$key] = $stored` for a short string in a variable as the
/// key, in a table nothing else uses: the table is searched once, whether
/// it has the key or not. A temporary string takes the place of a short
/// one, which waits in the temporary slot, as in [`swap_moved_text`].
/// `false`, with nothing done, for anything else.
#[cfg(not(nphp_runtime))]
#[inline(never)]
pub(super) fn write_held_text(
    slot_cells: &mut [ScriptValue],
    (container_slot, key_slot): (u32, u32),
    stored_slot: u32,
    is_moved: bool,
) -> bool {
    // The array itself as its own element is the general way's.
    if stored_slot == container_slot {
        return false;
    }
    let stored_number = match slot_cells.get(stored_slot as usize) {
        Some(&ScriptValue::IntegerNumber(stored_number)) => Some(stored_number),
        None | Some(ScriptValue::NoValue) => return false,
        Some(_) => None,
    };
    let slot_pair = [container_slot as usize, key_slot as usize];
    let Ok(
        [
            ScriptValue::ArrayItems(array_value),
            ScriptValue::TextString(key_text),
        ],
    ) = slot_cells.get_disjoint_mut(slot_pair)
    else {
        return false;
    };
    let Some(held_key) = HeldKey::create_key(key_text) else {
        return false;
    };
    let Some(found_item) = array_value.search_own_text(held_key) else {
        return false;
    };
    let missed_key = match found_item {
        Ok(item_address) => {
            // Safety: the element of an array nothing else uses, borrowed
            // here alone: the slot of the array is not read below.
            let held_item = unsafe { &mut *item_address.as_ptr() };
            if let Some(stored_number) = stored_number {
                held_item.write_over(ScriptValue::IntegerNumber(stored_number));
                return true;
            }
            write_stored_value(held_item, &mut slot_cells[stored_slot as usize], is_moved);
            return true;
        }
        Err(missed_key) => missed_key,
    };
    // More room is the general way's to make: it may be past the memory
    // limit, and the value is still the slot's then.
    if !array_value.has_free_place() {
        return false;
    }
    let new_key = KeyText::share_text(key_text);
    let new_item = take_stored_value(&mut slot_cells[stored_slot as usize], is_moved);
    let Some(ScriptValue::ArrayItems(array_value)) = slot_cells.get_mut(container_slot as usize)
    else {
        return false;
    };
    // Safety: what the search just gave, of this array, with nothing of
    // it changed since.
    unsafe { array_value.add_missed_text(missed_key, new_key, new_item) }.is_ok()
}

/// Code from `eval` in a compiled program writes the general way.
#[cfg(nphp_runtime)]
#[inline(always)]
pub(super) fn write_held_text(
    _slot_cells: &mut [ScriptValue],
    _found_slots: (u32, u32),
    _stored_slot: u32,
    _is_moved: bool,
) -> bool {
    false
}

/// The value a slot gives to an array: a temporary one is given away, and
/// a whole number stays, as in [`release_moved`].
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn take_stored_value(stored_value: &mut ScriptValue, is_moved: bool) -> ScriptValue {
    if is_moved && !matches!(stored_value, ScriptValue::IntegerNumber(_)) {
        stored_value.take_value()
    } else {
        stored_value.clone()
    }
}

/// [`swap_moved_text`] for [`write_keyed_item`].
#[inline(never)]
fn swap_keyed_text(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    (container_slot, key_operand): (u32, ValueOperand),
    stored_slot: u32,
) -> bool {
    swap_moved_text(
        slot_cells,
        (container_slot, stored_slot),
        |slot_cells, array_view| {
            find_operand_key(slot_cells, constant_values, key_operand)
                .and_then(|array_key| array_view.find_key_place(array_key))
        },
    )
}

/// The value of an element found with no search, of the types a slot is
/// given with no call.
pub(super) enum NearbyValue {
    WholeNumber(i64),
    TextString(TextValue),
}

impl NearbyValue {
    /// `None` for an element of any other type, and for a string in code
    /// from `eval` of a compiled program, whose arrays keep others.
    #[inline(always)]
    fn read_nearby(item_value: &ItemValue) -> Option<Self> {
        if let Some(whole_number) = item_value.read_whole() {
            return Some(NearbyValue::WholeNumber(whole_number));
        }
        #[cfg(not(nphp_runtime))]
        if let ScriptValue::TextString(text_value) = item_value {
            return Some(NearbyValue::TextString(text_value.clone()));
        }
        None
    }
}

/// The whole number of `$container['<key>']`, as [`read_nearby_value`].
#[inline(always)]
pub(super) fn read_nearby_known(
    slot_cells: &[ScriptValue],
    constant_values: ConstantValues<'_>,
    container_slot: StepSlot,
    known_key: KnownKey,
) -> Option<i64> {
    find_nearby_known(slot_cells, constant_values, container_slot, known_key)?.read_whole()
}

/// The whole number or the string of `$container['<key>']` where the key
/// is found with no search ([`ArrayView::find_nearby_text`]): `None` for
/// anything else, which says nothing of the element.
#[inline(always)]
pub(super) fn read_nearby_value(
    slot_cells: &[ScriptValue],
    constant_values: ConstantValues<'_>,
    container_slot: StepSlot,
    known_key: KnownKey,
) -> Option<NearbyValue> {
    find_nearby_known(slot_cells, constant_values, container_slot, known_key)
        .and_then(NearbyValue::read_nearby)
}

/// The element of [`read_nearby_known`] and [`read_nearby_value`].
#[inline(always)]
fn find_nearby_known<'slot>(
    slot_cells: &'slot [ScriptValue],
    constant_values: ConstantValues<'_>,
    container_slot: StepSlot,
    known_key: KnownKey,
) -> Option<&'slot ItemValue> {
    let (Some(ScriptValue::ArrayItems(array_value)), Some(ScriptValue::TextString(key_text))) = (
        slot_cells.get(usize::from(container_slot)),
        constant_values.get(known_key.constant_index as usize),
    ) else {
        return None;
    };
    array_value
        .find_view()
        .find_nearby_text(known_key.key_hash, find_known_text(key_text)?)
}

/// The whole number of `$container[<whole number>]`, as
/// [`read_nearby_known`].
#[inline(always)]
pub(super) fn read_nearby_keyed(
    slot_cells: &[ScriptValue],
    container_slot: StepSlot,
    key_number: i64,
) -> Option<i64> {
    let Some(ScriptValue::ArrayItems(array_value)) = slot_cells.get(usize::from(container_slot))
    else {
        return None;
    };
    array_value
        .find_view()
        .find_nearby_number(key_number)?
        .read_whole()
}

/// `$container['<key>'] = <whole number>` over the whole number of an
/// element found with no search, in an array nothing else uses: `false`,
/// with nothing done, for any other.
#[inline(always)]
pub(super) fn write_nearby_known(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    (container_slot, known_key): (StepSlot, KnownKey),
    new_number: i64,
) -> bool {
    let (Some(ScriptValue::ArrayItems(array_value)), Some(ScriptValue::TextString(key_text))) = (
        slot_cells.get_mut(usize::from(container_slot)),
        constant_values.get(known_key.constant_index as usize),
    ) else {
        return false;
    };
    let Some(known_text) = find_known_text(key_text) else {
        return false;
    };
    match array_value.find_nearby_text_mut(known_key.key_hash, known_text) {
        Some(held_item) if held_item.read_whole().is_some() => {
            held_item.write_over(ItemValue::create_number(NumberValue::IntegerNumber(
                new_number,
            )));
            true
        }
        _ => false,
    }
}

/// `$container[<whole number>] = <whole number>`, as
/// [`write_nearby_known`].
#[inline(always)]
pub(super) fn write_nearby_keyed(
    slot_cells: &mut [ScriptValue],
    container_slot: StepSlot,
    key_number: i64,
    new_number: i64,
) -> bool {
    let Some(ScriptValue::ArrayItems(array_value)) =
        slot_cells.get_mut(usize::from(container_slot))
    else {
        return false;
    };
    match array_value.find_nearby_number_mut(key_number) {
        Some(held_item) if held_item.read_whole().is_some() => {
            held_item.write_over(ItemValue::create_number(NumberValue::IntegerNumber(
                new_number,
            )));
            true
        }
        _ => false,
    }
}

/// `$container[<whole number>] = <whole number>` where the table does it
/// in place ([`ArrayValue::store_number_item`]): `false`, with nothing
/// done, for any other.
#[inline(never)]
pub(super) fn store_keyed_number(
    slot_cells: &mut [ScriptValue],
    container_slot: StepSlot,
    key_number: i64,
    new_number: i64,
) -> bool {
    let Some(ScriptValue::ArrayItems(array_value)) =
        slot_cells.get_mut(usize::from(container_slot))
    else {
        return false;
    };
    array_value
        .store_number_item(
            key_number,
            ItemValue::create_number(NumberValue::IntegerNumber(new_number)),
        )
        .is_ok()
}

/// `$container[<key>] += <whole number>`, `-=`, `++` and `--`
/// where the element holds a whole number and nothing else uses the
/// array: changed in its place, with none of what a path of several keys
/// needs (improvement 18.3). `false`, with nothing done, for any other.
#[inline(always)]
pub(super) fn change_keyed_number(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    (container_slot, quick_key): (StepSlot, QuickKey),
    (path_action, stored_operand): (PathAction, StoredOperand),
) -> bool {
    let is_adding = match path_action {
        PathAction::ComputeNumber(ArithmeticOperator::AddOperator) => true,
        PathAction::ComputeNumber(ArithmeticOperator::SubtractOperator) => false,
        PathAction::StepValue { step_direction, .. } => step_direction == StepDirection::StepUp,
        _ => return false,
    };
    let changed_by = match path_action {
        PathAction::StepValue { .. } => 1,
        _ if stored_operand == StoredOperand::NO_VALUE => return false,
        _ => {
            match read_operand_number(slot_cells, constant_values, stored_operand.find_operand()) {
                Some(NumberValue::IntegerNumber(whole_number)) => whole_number,
                _ => return false,
            }
        }
    };
    let Some(read_key) = quick_key.read_key(slot_cells, constant_values) else {
        return false;
    };
    let Some(ScriptValue::ArrayItems(array_value)) =
        slot_cells.get_mut(usize::from(container_slot))
    else {
        return false;
    };
    if !array_value.is_unshared() {
        return false;
    }
    let found_item = match read_key {
        ReadKey::WholeNumber(key_number) => array_value.find_number_item_mut(key_number),
        ReadKey::KnownText(key_text, key_hash) => array_value.find_text_item_mut(
            key_hash,
            find_known_text(key_text),
            (key_text, TextValue::find_bytes),
        ),
        ReadKey::NextPlace => return false,
    };
    let Ok(held_item) = found_item else {
        return false;
    };
    let ValueView::IntegerNumber(held_number) = held_item.view_value() else {
        return false;
    };
    let new_number = if is_adding {
        held_number.checked_add(changed_by)
    } else {
        held_number.checked_sub(changed_by)
    };
    let Some(new_number) = new_number else {
        return false;
    };
    held_item.write_over(ItemValue::create_number(NumberValue::IntegerNumber(
        new_number,
    )));
    true
}

/// `unset($container[<whole number>])` where the table does it in place
/// ([`ArrayValue::remove_number_item`]), and `unset($container[$key])`
/// for a string in a variable ([`remove_keyed_text`]): `false`, with
/// nothing done, for any other key and any other container.
#[inline(never)]
pub(super) fn remove_quick_number(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    container_slot: StepSlot,
    quick_key: QuickKey,
) -> bool {
    let Some(ReadKey::WholeNumber(key_number)) = quick_key.read_key(slot_cells, constant_values)
    else {
        return remove_keyed_text(slot_cells, container_slot, quick_key);
    };
    let Some(ScriptValue::ArrayItems(array_value)) =
        slot_cells.get_mut(usize::from(container_slot))
    else {
        return false;
    };
    array_value.remove_number_item(key_number)
}

/// `unset($container[$key])` for a string in a variable and an array in
/// another: the array takes the element out itself, with none of what a
/// path of several keys needs (improvement 18.3). `false`, with nothing
/// done, for any other key and any other container.
#[inline(never)]
fn remove_keyed_text(
    slot_cells: &mut [ScriptValue],
    container_slot: StepSlot,
    quick_key: QuickKey,
) -> bool {
    // The usual key: a string of a few bytes, held in the variable.
    if remove_held_text(slot_cells, (container_slot, quick_key.key_slot)) {
        return true;
    }
    if quick_key.key_kind != QuickKind::WholeNumber || quick_key.key_slot == NO_KEY_SLOT {
        return false;
    }
    // Never the same slot: one has an array, the other a string.
    let Ok([container_value, key_value]) =
        slot_cells.get_disjoint_mut([usize::from(container_slot), usize::from(quick_key.key_slot)])
    else {
        return false;
    };
    let (ScriptValue::ArrayItems(array_value), ScriptValue::TextString(key_text)) =
        (container_value, &*key_value)
    else {
        return false;
    };
    match find_text_key(key_text.find_bytes()) {
        ArrayKey::TextKey(key_bytes)
            if array_value.remove_text_item(ByteKey::create_key(key_bytes)) =>
        {
            true
        }
        array_key => array_value.remove_item(array_key).is_ok(),
    }
}

/// [`remove_keyed_text`] for a short string that the interpreter holds:
/// `false`, with nothing done, for any other key and container, and for
/// [`NO_KEY_SLOT`].
#[cfg(not(nphp_runtime))]
#[inline(never)]
pub(super) fn remove_held_text(
    slot_cells: &mut [ScriptValue],
    (container_slot, key_slot): (StepSlot, StepSlot),
) -> bool {
    let slot_pair = [usize::from(container_slot), usize::from(key_slot)];
    if let Ok(
        [
            ScriptValue::ArrayItems(array_value),
            ScriptValue::TextString(key_text),
        ],
    ) = slot_cells.get_disjoint_mut(slot_pair)
        && let Some(held_key) = HeldKey::create_key(key_text)
    {
        return array_value.remove_text_item(held_key);
    }
    false
}

/// Code from `eval` in a compiled program looks for the key's bytes.
#[cfg(nphp_runtime)]
#[inline(always)]
pub(super) fn remove_held_text(
    _slot_cells: &mut [ScriptValue],
    _found_slots: (StepSlot, StepSlot),
) -> bool {
    false
}

/// Whether `$container[$key]` is an element with a value that is not
/// `null`, for an array and a whole number as the key; `None` for any
/// other container or key.
#[inline(always)]
pub(super) fn check_number_item(
    slot_cells: &[ScriptValue],
    container_slot: u32,
    key_slot: u32,
) -> Option<bool> {
    let (Some(ScriptValue::ArrayItems(array_value)), Some(&ScriptValue::IntegerNumber(key_number))) = (
        slot_cells.get(container_slot as usize),
        slot_cells.get(key_slot as usize),
    ) else {
        return None;
    };
    Some(
        array_value
            .find_view()
            .find_number_item(key_number)
            .is_some_and(|found_item| !found_item.is_missing()),
    )
}

/// `target = <array written in the script>[$key]`, for a whole number in a
/// list; `false`, with nothing done, for any other.
#[cfg(not(nphp_runtime))]
#[inline(never)]
pub(super) fn read_written_item(
    slot_cells: &mut [ScriptValue],
    container_value: Option<&ScriptValue>,
    [target_slot, key_slot]: [StepSlot; 2],
) -> bool {
    if let Some(ScriptValue::ArrayItems(array_value)) = container_value
        && let Some(&ScriptValue::IntegerNumber(key_number)) = slot_cells.get(usize::from(key_slot))
        && let Some(list_items) = array_value.find_view().read_list_items()
        // A key below 0 is past every place.
        && let Some(list_item) = list_items.get(key_number as usize)
        && let Some(found_value) = read_item(list_item)
        && let Some(target_cell) = slot_cells.get_mut(usize::from(target_slot))
    {
        *target_cell = found_value;
        return true;
    }
    false
}

/// The name of `$source`'s type in a list written in the program, by its
/// [`CastKind::TypeNumber`]; `false`, with nothing done, for a variable
/// with no value.
#[cfg(not(nphp_runtime))]
#[inline(never)]
pub(super) fn name_slot_type(
    slot_cells: &mut [ScriptValue],
    names_value: Option<&ScriptValue>,
    [target_slot, source_slot]: [StepSlot; 2],
) -> bool {
    let type_number = match slot_cells.get(usize::from(source_slot)) {
        None | Some(ScriptValue::NoValue) => return false,
        Some(named_value) => named_value.view_value().find_type_number(),
    };
    if let Some(ScriptValue::ArrayItems(names_array)) = names_value
        && let Some(name_items) = names_array.find_view().read_list_items()
        && let Some(ScriptValue::TextString(type_name)) = name_items.get(type_number as usize)
        && let Some(target_cell) = slot_cells.get_mut(usize::from(target_slot))
    {
        super::number_steps::replace_value(target_cell, ScriptValue::TextString(type_name.clone()));
        return true;
    }
    false
}

/// `target = $container[$key]`, as [`read_known_item`]. A whole number or a
/// string of a list, read at a whole number, takes no call: such a read
/// has nothing to keep aside, and its slots come in registers.
#[inline(never)]
pub(super) fn read_slot_item(
    slot_cells: &mut [ScriptValue],
    target_slot: u32,
    container_slot: u32,
    key_slot: u32,
    read_kind: OffsetReadKind,
) -> bool {
    if let Some(ScriptValue::ArrayItems(array_value)) = slot_cells.get(container_slot as usize)
        && let Some(&ScriptValue::IntegerNumber(key_number)) = slot_cells.get(key_slot as usize)
        && let Some(list_items) = array_value.find_view().read_list_items()
        // A key below 0 is past every place.
        && let Some(list_item) = list_items.get(key_number as usize)
    {
        let found_number = list_item.read_whole();
        // The elements of `eval` in a compiled program are no script values.
        #[cfg(not(nphp_runtime))]
        let found_text = match list_item {
            ScriptValue::TextString(text_value) => Some(core::ptr::from_ref(text_value)),
            _ => None,
        };
        #[cfg(not(nphp_runtime))]
        let found_closure = match list_item {
            ScriptValue::ClosureItem(closure_value) => Some(closure_value.share_quickly()),
            _ => None,
        };
        let target_cell = slot_cells.get_mut(target_slot as usize);
        if let Some(found_number) = found_number {
            if let Some(target_cell) = target_cell
                && !matches!(
                    target_cell,
                    ScriptValue::TextString(_) | ScriptValue::ArrayItems(_)
                )
            {
                target_cell.put_whole(found_number);
                return true;
            }
        } else {
            #[cfg(not(nphp_runtime))]
            if let Some(found_closure) = found_closure {
                let Some(target_cell) = target_cell else {
                    return false;
                };
                target_cell.write_over(ScriptValue::ClosureItem(found_closure));
                return true;
            }
            #[cfg(not(nphp_runtime))]
            if let Some(found_text) = found_text
                && let Some(target_cell) = target_cell
                && match target_cell {
                    ScriptValue::TextString(held_text) => !held_text.is_only_user(),
                    ScriptValue::ArrayItems(_) => false,
                    _ => true,
                }
            {
                target_cell.put_null();
                // Safety: the list still holds the string: what the target
                // let go of was no array, and a string with other users.
                let found_text = unsafe { &*found_text };
                target_cell.put_text(found_text.clone());
                return true;
            }
        }
    }
    read_other_item(slot_cells, target_slot, container_slot, key_slot, read_kind)
}

/// [`read_slot_item`] for every other read.
#[inline(never)]
fn read_other_item(
    slot_cells: &mut [ScriptValue],
    target_slot: u32,
    container_slot: u32,
    key_slot: u32,
    read_kind: OffsetReadKind,
) -> bool {
    // A whole number as the key: looked for where it was last found.
    if let (
        Some(ScriptValue::ArrayItems(array_value)),
        Some(&ScriptValue::IntegerNumber(key_number)),
    ) = (
        slot_cells.get(container_slot as usize),
        slot_cells.get(key_slot as usize),
    ) {
        let found_item = array_value.find_view().find_number_item(key_number);
        let Some(found_value) = give_found_item(found_item, read_kind) else {
            return false;
        };
        write_found_item(slot_cells, target_slot, found_value);
        return true;
    }
    read_slot_slowly(
        slot_cells,
        [target_slot, container_slot, key_slot],
        read_kind,
    )
}

/// [`read_slot_item`] for a key that is no whole number.
#[inline(never)]
pub(super) fn read_slot_slowly(
    slot_cells: &mut [ScriptValue],
    [target_slot, container_slot, key_slot]: [u32; 3],
    read_kind: OffsetReadKind,
) -> bool {
    // A short string, as nearly every key is: by the string itself.
    #[cfg(not(nphp_runtime))]
    if let (Some(ScriptValue::ArrayItems(array_value)), Some(ScriptValue::TextString(key_text))) = (
        slot_cells.get(container_slot as usize),
        slot_cells.get(key_slot as usize),
    ) && let Some(held_key) = HeldKey::create_key(key_text)
    {
        let found_item = array_value.find_view().find_held_text(held_key);
        let Some(found_value) = give_found_item(found_item, read_kind) else {
            return false;
        };
        write_found_item(slot_cells, target_slot, found_value);
        return true;
    }
    read_item_at(
        slot_cells,
        &[],
        (
            target_slot,
            ValueOperand::SlotValue(container_slot),
            ValueOperand::SlotValue(key_slot),
        ),
        read_kind,
    )
}

/// A whole number as an element of an array.
#[inline(always)]
pub(super) fn create_number_item(whole_number: i64) -> ItemValue {
    ItemValue::create_number(NumberValue::IntegerNumber(whole_number))
}

/// `$container[] = <whole number>` where the list has room: `false`, with
/// nothing done, for any other.
#[inline(always)]
pub(super) fn append_number(
    slot_cells: &mut [ScriptValue],
    container_slot: StepSlot,
    added_number: i64,
) -> bool {
    let Some(ScriptValue::ArrayItems(array_value)) =
        slot_cells.get_mut(usize::from(container_slot))
    else {
        return false;
    };
    array_value
        .append_quickly(create_number_item(added_number))
        .is_none()
}

/// The array at a place of the one a variable holds, in a slot of its own
/// ([`TAKE_INNER_FUNCTION`]); `null` there when it can't be taken.
#[cfg(not(nphp_runtime))]
#[inline(never)]
pub(super) fn take_slot_array(
    slot_cells: &mut [ScriptValue],
    [target_slot, kept_slot]: [usize; 2],
    place_index: usize,
) -> bool {
    let Ok([target_cell, kept_cell]) = slot_cells.get_disjoint_mut([target_slot, kept_slot]) else {
        return false;
    };
    let inner_array = kept_cell
        .find_array_mut()
        .and_then(|kept_array| kept_array.take_inner_array(place_index));
    target_cell.write_over(match inner_array {
        Some(inner_array) => ScriptValue::ArrayItems(inner_array),
        None => ScriptValue::NullValue,
    });
    true
}

/// `array_push($container, ...)` of values in slots of their own, where
/// the list has room for them: how many elements it has then. `None`, with
/// nothing done, for any other. A whole number stays in its slot, which
/// the next turn gives another with nothing to let go of.
#[cfg(not(nphp_runtime))]
#[inline(never)]
pub(super) fn push_slot_items(
    slot_cells: &mut [ScriptValue],
    container_slot: StepSlot,
    (argument_slot, argument_count): (StepSlot, u8),
) -> Option<u32> {
    let first_argument = usize::from(argument_slot);
    let first_container = usize::from(container_slot);
    let Ok([container_cells, argument_cells]) = slot_cells.get_disjoint_mut([
        first_container..first_container + 1,
        first_argument..first_argument + usize::from(argument_count),
    ]) else {
        return None;
    };
    let ScriptValue::ArrayItems(changed_array) = &mut container_cells[0] else {
        return None;
    };
    changed_array.push_quickly(argument_cells)
}

/// `target = array_pop($container)` of a list: `false`, with nothing done,
/// for any other array and an empty one.
#[cfg(not(nphp_runtime))]
#[inline(never)]
pub(super) fn pop_slot_item(
    slot_cells: &mut [ScriptValue],
    target_slot: StepSlot,
    container_slot: StepSlot,
) -> bool {
    let Ok([target_cell, container_cell]) =
        slot_cells.get_disjoint_mut([usize::from(target_slot), usize::from(container_slot)])
    else {
        return false;
    };
    let ScriptValue::ArrayItems(changed_array) = container_cell else {
        return false;
    };
    if let ScriptValue::IntegerNumber(target_number) = target_cell
        && let Some(last_number) = changed_array.take_last_number()
    {
        *target_number = last_number;
        return true;
    }
    let Some(last_item) = changed_array.take_last_quickly() else {
        return false;
    };
    target_cell.write_split(SplitValue::create_split(last_item));
    true
}

/// The turns of `for (...; $key < <limit>; $key++) { $total +=
/// $list[$key]; }` from one key on, for as long as each element is a whole
/// number of the list and the total stays one: the key after the last
/// turn run, the total, and the last element read. `None` when not one
/// turn runs this way; the step then runs as it does alone.
#[inline(never)]
pub(super) fn add_list_turns(
    slot_cells: &[ScriptValue],
    container_slot: StepSlot,
    [first_key, limit_value, first_total]: [i64; 3],
) -> Option<[i64; 3]> {
    let Some(ScriptValue::ArrayItems(array_value)) = slot_cells.get(usize::from(container_slot))
    else {
        return None;
    };
    let list_items = array_value.find_view().read_list_items()?;
    let mut key_place = usize::try_from(first_key).ok()?;
    let mut total_number = first_total;
    let mut found_number = None;
    while let Some(list_item) = list_items.get(key_place)
        && let Some(item_number) = list_item.read_whole()
        && let Some(new_total) = total_number.checked_add(item_number)
    {
        total_number = new_total;
        found_number = Some(item_number);
        key_place += 1;
        // A list has fewer places than the largest whole number.
        if key_place as i64 >= limit_value {
            break;
        }
    }
    Some([key_place as i64, total_number, found_number?])
}

/// The turns of `for (...; $key < <limit>; $key++) { $list[] = $other +
/// $key; }`: as many of `wanted_count` numbers from `first_number` on as
/// the list has room for. How many were added: 0 when the step is to run
/// as it does alone.
#[inline(never)]
pub(super) fn append_number_turns(
    slot_cells: &mut [ScriptValue],
    container_slot: StepSlot,
    first_number: i64,
    wanted_count: usize,
) -> usize {
    let Some(ScriptValue::ArrayItems(array_value)) =
        slot_cells.get_mut(usize::from(container_slot))
    else {
        return 0;
    };
    array_value.append_number_run(first_number, wanted_count)
}

/// The list and the source of `$container[] = $source`, and whether the source
/// is a temporary value read for the last time; `None` for any other step.
pub(super) fn find_slot_append(
    step_items: &[RunInstruction],
    step_index: usize,
) -> Option<(u32, StoredOperand, bool)> {
    match step_items.get(step_index..step_index + 2)? {
        [
            RunInstruction::ItemStep(CodeInstruction::ChangePath {
                result_slot: NO_RESULT_SLOT,
                container_slot,
                stored_operand,
                path_action: PathAction::StoreValue,
                key_count: 1,
                is_moved,
            }),
            RunInstruction::GeneralStep(CodeInstruction::PathKey { key_operand: None }),
        ] => Some((*container_slot, *stored_operand, *is_moved)),
        _ => None,
    }
}

/// `target = count($source)`, as [`read_known_item`].
#[inline(never)]
pub(super) fn count_slot_items(
    slot_cells: &mut [ScriptValue],
    [target_slot, source_slot]: [u32; 2],
) -> bool {
    let ScriptValue::ArrayItems(array_value) = &slot_cells[source_slot as usize] else {
        return false;
    };
    let element_count = array_value.find_view().count_elements() as i64;
    slot_cells[target_slot as usize].put_whole(element_count);
    true
}

/// `target = array_push(<variable>, ...)` and the others
/// ([`CodeInstruction::ChangeArray`]) that need no message: `false`, with
/// nothing done, for any other call.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn change_item_array(
    slot_cells: &mut [ScriptValue],
    [target_slot, changed_slot]: [u32; 2],
    (argument_slot, argument_count): (u32, u32),
    (function_place, call_bits): (u8, u8),
) -> bool {
    let first_changed = changed_slot as usize;
    let first_argument = argument_slot as usize;
    let argument_range = first_argument..first_argument + argument_count as usize;
    let Ok([changed_cells, argument_cells]) =
        slot_cells.get_disjoint_mut([first_changed..first_changed + 1, argument_range])
    else {
        return false;
    };
    let function_number = super::find_array_number(function_place);
    if is_written_join(function_number) {
        let is_done = crate::quick_builds::join_written_items(
            function_number,
            &mut changed_cells[0],
            argument_cells,
            call_bits,
        );
        slot_cells[target_slot as usize].write_split(SplitValue::create_split(if is_done {
            ScriptValue::BooleanValue(true)
        } else {
            ScriptValue::NullValue
        }));
        return true;
    }
    let ScriptValue::ArrayItems(changed_array) = &mut changed_cells[0] else {
        return false;
    };
    let Some(given_value) = crate::quick_changes::change_quick_array(
        function_number,
        changed_array,
        argument_cells,
        target_slot != NO_RESULT_SLOT,
        SplitValue::create_split,
    ) else {
        return false;
    };
    if target_slot != NO_RESULT_SLOT {
        slot_cells[target_slot as usize].write_split(given_value);
    }
    true
}

/// `target = next(<array>)` and the others ([`CodeInstruction::UsePointer`]):
/// `false`, with nothing done, for a value that is no array, and past a
/// memory limit.
#[inline(always)]
fn use_array_pointer(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    (target_slot, source_operand, is_moved): (u32, ValueOperand, bool),
    pointer_use: PointerUse,
) -> bool {
    if let ValueOperand::SlotValue(array_slot) = source_operand
        && !is_moved
        && let Some(ScriptValue::ArrayItems(array_value)) = slot_cells.get_mut(array_slot as usize)
        && let Some(item_place) = array_value.move_pointer_quickly(pointer_use)
    {
        let array_view = array_value.find_view();
        // A value that is there is read, and a key that is no string.
        let pointed_value = if pointer_use != PointerUse::ReadKey {
            give_found_item(
                array_view.find_place_value(item_place),
                OffsetReadKind::PlainRead,
            )
        } else if array_view.is_list() {
            Some(Ok(item_place as i64))
        } else {
            None
        };
        if let Some(pointed_value) = pointed_value {
            write_found_item(slot_cells, target_slot, pointed_value);
            return true;
        }
    }
    if pointer_use.is_moving() {
        let ValueOperand::SlotValue(array_slot) = source_operand else {
            return false;
        };
        let ScriptValue::ArrayItems(array_value) = &mut slot_cells[array_slot as usize] else {
            return false;
        };
        if array_value.move_pointer(pointer_use).is_err() {
            return false;
        }
    }
    let Some(array_value) = find_container(slot_cells, constant_values, source_operand) else {
        return false;
    };
    let Some(pointed_value) = read_pointed_value(array_value.find_view(), pointer_use) else {
        return false;
    };
    write_found_item(slot_cells, target_slot, pointed_value);
    if let ValueOperand::SlotValue(source_slot) = source_operand
        && is_moved
    {
        slot_cells[source_slot as usize].put_unset();
    }
    true
}

/// [`use_array_pointer`] of a variable, which keeps its array.
#[inline(never)]
pub(super) fn use_slot_pointer(
    slot_cells: &mut [ScriptValue],
    [target_slot, source_slot]: [StepSlot; 2],
    pointer_use: PointerUse,
) -> bool {
    let source_operand = ValueOperand::SlotValue(u32::from(source_slot));
    use_array_pointer(
        slot_cells,
        &[],
        (u32::from(target_slot), source_operand, false),
        pointer_use,
    )
}

/// What `current`, `key` and the others give of an array, by where its
/// pointer is: `false`, or `null` for its key, past the end.
pub(super) fn read_pointed_value(
    array_view: ArrayView<'_>,
    pointer_use: PointerUse,
) -> Option<Result<i64, SplitValue>> {
    let Some(item_place) = array_view.find_pointed_place() else {
        return Some(Err(SplitValue::create_split(match pointer_use {
            PointerUse::ReadKey => ScriptValue::NullValue,
            _ => ScriptValue::BooleanValue(false),
        })));
    };
    if pointer_use == PointerUse::ReadKey {
        return read_place_key(array_view, item_place);
    }
    give_found_item(
        array_view.find_place_value(item_place),
        OffsetReadKind::PlainRead,
    )
}

/// The key at a place that has a value; `None` past a memory limit.
#[inline(always)]
fn read_place_key(array_view: ArrayView<'_>, item_place: usize) -> Option<Result<i64, SplitValue>> {
    match array_view.find_place_text(item_place) {
        Some(key_text) => Some(Err(SplitValue::create_split(ScriptValue::TextString(
            read_key_text(item_place, key_text)?,
        )))),
        None => match array_view.find_place_key(item_place) {
            ArrayKey::WholeNumber(key_number) => Some(Ok(key_number)),
            ArrayKey::TextKey(_) => None,
        },
    }
}

/// The next turn of a `foreach` ([`RunInstruction::WalkNext`]): whether
/// there is one, whose value and key are then in their slots; `None` past
/// a memory limit.
#[inline(never)]
pub(super) fn walk_to_next(
    slot_cells: &mut [ScriptValue],
    [list_slot, value_slot, key_slot]: [u32; 3],
) -> Option<bool> {
    let list_index = list_slot as usize;
    let (Some(ScriptValue::ArrayItems(array_value)), Some(&ScriptValue::IntegerNumber(next_place))) =
        (slot_cells.get(list_index), slot_cells.get(list_index + 1))
    else {
        return Some(false);
    };
    let Some((item_place, item_value, place_key)) = array_value
        .find_view()
        .find_walked_place(next_place as usize)
    else {
        return Some(false);
    };
    let found_value = match item_value.read_whole() {
        Some(found_number) => Ok(found_number),
        None => Err(split_item(item_value)?),
    };
    // The value, then the key: with one variable for both, it is the key.
    if key_slot == NO_RESULT_SLOT {
        write_found_item(slot_cells, value_slot, found_value);
    } else {
        let found_key = match place_key {
            Ok(key_number) => Ok(key_number),
            Err(key_text) => Err(SplitValue::create_split(ScriptValue::TextString(
                read_key_text(item_place, key_text)?,
            ))),
        };
        write_found_item(slot_cells, value_slot, found_value);
        write_found_item(slot_cells, key_slot, found_key);
    }
    slot_cells[list_index + 1].put_whole(item_place as i64 + 1);
    Some(true)
}

/// Whether a key of an array is identical to a string or a whole number:
/// a string is no whole number.
#[inline(always)]
fn is_compared_key(place_key: Result<i64, &KeyText>, compared_value: &ScriptValue) -> bool {
    match (place_key, compared_value) {
        (Ok(key_number), &ScriptValue::IntegerNumber(compared_number)) => {
            key_number == compared_number
        }
        (Err(key_text), ScriptValue::TextString(compared_text)) => {
            is_same_key(key_text, compared_text)
        }
        _ => false,
    }
}

/// What [`walk_to_compared`] found.
pub(super) enum ComparedWalk {
    /// No element is left.
    NoneLeft,
    /// An element whose key is the string.
    SameKey,
    /// An element with another key.
    OtherKey,
}

/// The next turn of a `foreach` whose first step compares the key with a
/// string written in the script (`if ($key === '<string>')`): the walk as
/// [`walk_to_next`] does it, and whether the key is that string. With
/// `ends_walk`, the step after the loop lets go of the walked array, and
/// with no element left that is done here. `None`, with nothing done, for
/// what the steps do apart.
#[inline(never)]
pub(super) fn walk_to_compared(
    slot_cells: &mut [ScriptValue],
    [list_slot, value_slot, key_slot]: [StepSlot; 3],
    compared_value: &ScriptValue,
    ends_walk: bool,
) -> Option<ComparedWalk> {
    let (list_index, value_index, key_index) = (
        usize::from(list_slot),
        usize::from(value_slot),
        usize::from(key_slot),
    );
    let (Some(ScriptValue::ArrayItems(array_value)), Some(&ScriptValue::IntegerNumber(next_place))) =
        (slot_cells.get(list_index), slot_cells.get(list_index + 1))
    else {
        return None;
    };
    if value_index.max(key_index) >= slot_cells.len()
        || !matches!(
            compared_value,
            ScriptValue::TextString(_) | ScriptValue::IntegerNumber(_)
        )
    {
        return None;
    }
    let Some((item_place, item_value, place_key)) = array_value
        .find_view()
        .find_walked_place(next_place as usize)
    else {
        if ends_walk {
            slot_cells[list_index].put_unset();
        }
        return Some(ComparedWalk::NoneLeft);
    };
    // All of it is read before any of it is written: the value first,
    // then the key, as PHP writes them.
    let is_same = is_compared_key(place_key, compared_value);
    let walked_value = read_walked_value(item_value)?;
    let walked_key = read_walked_key(item_place, place_key)?;
    write_walked_number(&mut slot_cells[list_index + 1], item_place as i64 + 1);
    write_walked_value(&mut slot_cells[value_index], walked_value);
    write_walked_value(&mut slot_cells[key_index], walked_key);
    Some(if is_same {
        ComparedWalk::SameKey
    } else {
        ComparedWalk::OtherKey
    })
}

/// The value of an element a `foreach` walked to, for its variable: a
/// whole number, or (`Err`) any other value.
#[inline(always)]
fn read_walked_value(item_value: &ItemValue) -> Option<Result<i64, SplitValue>> {
    Some(match item_value.read_whole() {
        Some(found_number) => Ok(found_number),
        None => Err(split_item(item_value)?),
    })
}

/// The key of an element a `foreach` walked to, for its variable.
#[inline(always)]
fn read_walked_key(
    item_place: usize,
    place_key: Result<i64, &KeyText>,
) -> Option<Result<i64, SplitValue>> {
    Some(match place_key {
        Ok(key_number) => Ok(key_number),
        Err(key_text) => Err(SplitValue::create_split(ScriptValue::TextString(
            read_key_text(item_place, key_text)?,
        ))),
    })
}

/// Writes what a `foreach` walked to in its variable.
#[inline(always)]
fn write_walked_value(slot_cell: &mut ScriptValue, walked_value: Result<i64, SplitValue>) {
    match walked_value {
        Ok(whole_number) => write_walked_number(slot_cell, whole_number),
        Err(other_value) => slot_cell.write_split(other_value),
    }
}

/// Writes a whole number in a slot, which most often holds one.
#[inline(always)]
fn write_walked_number(slot_cell: &mut ScriptValue, whole_number: i64) {
    match slot_cell {
        ScriptValue::IntegerNumber(held_number) => *held_number = whole_number,
        slot_cell => slot_cell.put_whole(whole_number),
    }
}

/// [`walk_to_compared`] for a turn that is `$total += $value` and nothing
/// else when the key is another: such turns run here, one after the
/// other, for as long as each value is a whole number and the total stays
/// one, with no variable written for them but the total. It stops at the
/// first element of any other kind, walked to as `walk_to_compared` does
/// it, and past the last one; the value and the key are then those of the
/// last element there was, as the turns' own steps leave them. The total
/// is another variable than the value and the key.
#[inline(never)]
pub(super) fn walk_added_run(
    slot_cells: &mut [ScriptValue],
    [list_slot, value_slot, key_slot, total_slot]: [StepSlot; 4],
    compared_value: &ScriptValue,
    ends_walk: bool,
) -> Option<ComparedWalk> {
    let (list_index, value_index, key_index, total_index) = (
        usize::from(list_slot),
        usize::from(value_slot),
        usize::from(key_slot),
        usize::from(total_slot),
    );
    let (
        Some(ScriptValue::ArrayItems(array_value)),
        Some(&ScriptValue::IntegerNumber(next_place)),
        Some(&ScriptValue::IntegerNumber(first_total)),
    ) = (
        slot_cells.get(list_index),
        slot_cells.get(list_index + 1),
        slot_cells.get(total_index),
    )
    else {
        // A total that is no whole number: one turn, which its steps end.
        return walk_to_compared(
            slot_cells,
            [list_slot, value_slot, key_slot],
            compared_value,
            ends_walk,
        );
    };
    if value_index.max(key_index) >= slot_cells.len()
        || total_slot == value_slot
        || total_slot == key_slot
        || !matches!(
            compared_value,
            ScriptValue::TextString(_) | ScriptValue::IntegerNumber(_)
        )
    {
        return None;
    }
    let array_view = array_value.find_view();
    let mut walk_place = next_place as usize;
    let mut total_number = first_total;
    // The last element added here: its variables are written at the end.
    let mut added_item = None;
    let stopped_item = loop {
        let Some((item_place, item_value, place_key)) = array_view.find_walked_place(walk_place)
        else {
            break None;
        };
        let is_same = is_compared_key(place_key, compared_value);
        if !is_same
            && let Some(item_number) = item_value.read_whole()
            && let Some(new_total) = total_number.checked_add(item_number)
        {
            total_number = new_total;
            added_item = Some((item_number, place_key));
            walk_place = item_place + 1;
            continue;
        }
        break Some((item_place, item_value, place_key, is_same));
    };
    // All of it is read before any of it is written.
    let (walked_pair, compared_walk) = match stopped_item {
        None => (
            match added_item {
                Some((item_number, place_key)) => {
                    // It is the element before `walk_place`.
                    Some((Ok(item_number), read_walked_key(walk_place - 1, place_key)?))
                }
                None => None,
            },
            ComparedWalk::NoneLeft,
        ),
        Some((item_place, item_value, place_key, is_same)) => {
            walk_place = item_place + 1;
            (
                Some((
                    read_walked_value(item_value)?,
                    read_walked_key(item_place, place_key)?,
                )),
                if is_same {
                    ComparedWalk::SameKey
                } else {
                    ComparedWalk::OtherKey
                },
            )
        }
    };
    write_walked_number(&mut slot_cells[total_index], total_number);
    write_walked_number(&mut slot_cells[list_index + 1], walk_place as i64);
    if let Some((walked_value, walked_key)) = walked_pair {
        write_walked_value(&mut slot_cells[value_index], walked_value);
        write_walked_value(&mut slot_cells[key_index], walked_key);
    }
    if ends_walk && matches!(compared_walk, ComparedWalk::NoneLeft) {
        slot_cells[list_index].put_unset();
    }
    Some(compared_walk)
}

/// A `foreach ($source as $key => $value)` whose turns are `$total +=
/// $value` and nothing else but for one key, where every value before that
/// key is a whole number and the total stays one: all its turns up to that
/// key. The slots are left as the loop's own steps leave them: the total,
/// the place after the last element walked to (after `list_slot`), and the
/// value and the key of that element. `list_slot` holds no value once the
/// loop has ended, as it has with no element left and, with `is_break`, at
/// the key; it holds the array where the loop may go on after the key.
/// `None`, with nothing done, for anything else, which those steps do.
#[inline(never)]
pub(super) fn walk_whole_run(
    slot_cells: &mut [ScriptValue],
    [source_slot, list_slot, value_slot, key_slot, total_slot]: [StepSlot; 5],
    compared_key: Result<i64, &TextValue>,
    is_break: bool,
) -> Option<ComparedWalk> {
    let (list_index, value_index, key_index, total_index) = (
        usize::from(list_slot),
        usize::from(value_slot),
        usize::from(key_slot),
        usize::from(total_slot),
    );
    let (
        Some(ScriptValue::ArrayItems(array_value)),
        Some(&ScriptValue::IntegerNumber(first_total)),
    ) = (
        slot_cells.get(usize::from(source_slot)),
        slot_cells.get(total_index),
    )
    else {
        return None;
    };
    if value_index.max(key_index).max(list_index + 1) >= slot_cells.len() {
        return None;
    }
    // Kept while the variables are written, one of which may hold it.
    let walked_array = array_value.clone();
    let array_view = walked_array.find_view();
    let mut walk_place = 0;
    let mut total_number = first_total;
    // The last element walked to, the one before `walk_place`: its
    // variables are written at the end.
    let mut last_item = None;
    let compared_walk = loop {
        let Some((item_place, item_value, place_key)) = array_view.find_walked_place(walk_place)
        else {
            break ComparedWalk::NoneLeft;
        };
        walk_place = item_place + 1;
        last_item = Some((item_value, place_key));
        let is_same = match (place_key, compared_key) {
            (Ok(key_number), Ok(compared_number)) => key_number == compared_number,
            (Err(key_text), Err(compared_text)) => is_same_key(key_text, compared_text),
            _ => false,
        };
        if is_same {
            break ComparedWalk::SameKey;
        }
        total_number = total_number.checked_add(item_value.read_whole()?)?;
    };
    if let Some((item_value, place_key)) = last_item {
        // What there may be no memory for comes before anything is written.
        let key_text = match place_key {
            Ok(_) => None,
            Err(key_text) => Some(read_key_text(walk_place - 1, key_text)?),
        };
        if !put_item(&mut slot_cells[value_index], item_value) {
            return None;
        }
        let key_cell = &mut slot_cells[key_index];
        match (place_key, key_text) {
            (_, Some(key_text)) => key_cell.put_text(key_text),
            (Ok(key_number), None) => key_cell.put_whole(key_number),
            (Err(_), None) => {}
        }
    }
    write_walked_number(&mut slot_cells[total_index], total_number);
    if !is_break && matches!(compared_walk, ComparedWalk::SameKey) {
        slot_cells[list_index].put_array(walked_array);
    } else if !matches!(slot_cells[list_index], ScriptValue::NoValue) {
        slot_cells[list_index].put_unset();
    }
    write_walked_number(&mut slot_cells[list_index + 1], walk_place as i64);
    Some(compared_walk)
}

/// `target = (array) $source` of a whole number, a float or a boolean,
/// where the target holds a list nothing else uses, as a loop that casts
/// on each turn leaves it: that list is written again, with no block
/// freed and none made. `false`, with nothing done, for any other.
#[inline(never)]
pub(super) fn cast_to_list(
    slot_cells: &mut [ScriptValue],
    [target_slot, source_slot]: [u32; 2],
) -> bool {
    if !matches!(
        slot_cells.get(source_slot as usize),
        Some(
            ScriptValue::IntegerNumber(_)
                | ScriptValue::FloatNumber(_)
                | ScriptValue::BooleanValue(_)
        )
    ) {
        return false;
    }
    let Some(source_item) =
        copy_operand_item(slot_cells, &[], ValueOperand::SlotValue(source_slot))
    else {
        return false;
    };
    let Some(ScriptValue::ArrayItems(target_array)) = slot_cells.get_mut(target_slot as usize)
    else {
        return false;
    };
    target_array.refill_with_one(source_item)
}

/// Runs the step at `step_index`, one that makes, reads or writes an
/// array: the index of the step after it. `None`, with nothing done, for
/// what is not a usual case.
#[inline(never)]
pub(super) fn run_item_quickly(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    step_items: &[RunInstruction],
    step_index: usize,
) -> Option<usize> {
    let next_index = step_index + 1;
    let is_done = match *step_items.get(step_index)? {
        RunInstruction::ReadCharacterAt {
            target_slot,
            container_slot,
            offset_value,
            read_kind,
        } => read_item_at(
            slot_cells,
            constant_values,
            (
                target_slot,
                ValueOperand::SlotValue(container_slot),
                ValueOperand::ConstantValue(offset_value),
            ),
            read_kind,
        ),
        RunInstruction::ReadCharacterSlot {
            target_slot,
            container_slot,
            offset_slot,
            read_kind,
            ..
        } => read_item_at(
            slot_cells,
            constant_values,
            (
                target_slot,
                ValueOperand::SlotValue(container_slot),
                ValueOperand::SlotValue(offset_slot),
            ),
            read_kind,
        ),
        RunInstruction::WriteCharacter {
            container_slot,
            character_key,
            stored_operand,
            is_moved,
            ..
        } => write_item_at(
            slot_cells,
            constant_values,
            (container_slot, character_key.find_operand()),
            (stored_operand.find_operand(), is_moved),
        ),
        // From the loop of numbers only: the copy of an array written in
        // the script whose values that are worked out follow, when it
        // could not write them over the array their variable holds.
        RunInstruction::CopyConstant {
            target_slot,
            constant_index,
        } => {
            let ScriptValue::ArrayItems(written_array) = &constant_values[constant_index as usize]
            else {
                return None;
            };
            return Some(make_array(
                slot_cells,
                constant_values,
                (written_array.clone(), target_slot),
                (step_items, next_index),
            ));
        }
        RunInstruction::ItemStep(code_instruction) => match code_instruction {
            // A character of a string written in the script.
            CodeInstruction::ReadOffset {
                target_slot,
                container_operand: ValueOperand::ConstantItem(constant_index),
                key_operand: ValueOperand::SlotValue(key_slot),
                read_kind,
                ..
            } if matches!(
                constant_values[constant_index as usize],
                ScriptValue::TextString(_)
            ) =>
            {
                let ScriptValue::IntegerNumber(offset_value) = slot_cells[key_slot as usize] else {
                    return None;
                };
                let found_byte =
                    find_character(&constant_values[constant_index as usize], offset_value);
                read_kind != OffsetReadKind::ListRead
                    && found_byte.is_some_and(|text_byte| {
                        write_character_into(&mut slot_cells[target_slot as usize], text_byte)
                    })
            }
            CodeInstruction::ReadOffset {
                target_slot,
                container_operand,
                key_operand,
                read_kind,
                ..
            } => read_item_at(
                slot_cells,
                constant_values,
                (target_slot, container_operand, key_operand),
                read_kind,
            ),
            CodeInstruction::WriteOffset {
                result_slot: NO_RESULT_SLOT,
                container_slot,
                key_operand,
                stored_operand,
                is_moved,
            } => write_item_at(
                slot_cells,
                constant_values,
                (container_slot, key_operand),
                (stored_operand.find_operand(), is_moved),
            ),
            CodeInstruction::AddElement {
                target_slot,
                source_operand,
                key_operand,
                is_moved,
            } => match key_operand {
                Some(key_operand) => write_item_at(
                    slot_cells,
                    constant_values,
                    (target_slot, key_operand),
                    (source_operand, is_moved),
                ),
                None => append_item_to(
                    slot_cells,
                    constant_values,
                    target_slot,
                    (source_operand, is_moved),
                ),
            },
            CodeInstruction::SpreadArray { .. } => {
                spread_items(slot_cells, constant_values, code_instruction)
            }
            CodeInstruction::StartArray {
                target_slot,
                element_count,
                has_keys,
            } => {
                let array_shape = (has_keys, element_count as usize);
                #[cfg(not(nphp_runtime))]
                let remade_array = has_keys
                    .then(|| {
                        remake_array(
                            slot_cells,
                            target_slot,
                            (step_items, next_index),
                            array_shape,
                        )
                    })
                    .flatten();
                // The piece for `eval` holds its values otherwise.
                #[cfg(nphp_runtime)]
                let remade_array = None;
                let array_value =
                    remade_array.or_else(|| ArrayValue::create_started(array_shape))?;
                return Some(make_array(
                    slot_cells,
                    constant_values,
                    (array_value, target_slot),
                    (step_items, next_index),
                ));
            }
            CodeInstruction::SetPlace { target_slot, .. } => {
                let ScriptValue::ArrayItems(array_value) =
                    slot_cells[target_slot as usize].take_value()
                else {
                    return None;
                };
                let end_index = make_array(
                    slot_cells,
                    constant_values,
                    (array_value, target_slot),
                    (step_items, step_index),
                );
                return (end_index != step_index).then_some(end_index);
            }
            CodeInstruction::MoveValue {
                target_slot,
                source_slot,
            } => {
                let moved_value = slot_cells[source_slot as usize].take_value();
                slot_cells[target_slot as usize].write_over(moved_value);
                true
            }
            CodeInstruction::CountItems {
                target_slot,
                source_operand,
                is_moved,
                ..
            } => count_items_of(
                slot_cells,
                constant_values,
                target_slot,
                (source_operand, is_moved),
            ),
            CodeInstruction::UsePointer {
                target_slot,
                source_operand,
                pointer_use,
                is_moved,
            } => use_array_pointer(
                slot_cells,
                constant_values,
                (target_slot, source_operand, is_moved),
                pointer_use,
            ),
            #[cfg(not(nphp_runtime))]
            CodeInstruction::ChangeArray {
                changed_slot,
                argument_slot,
                function_place,
                call_bits,
                ..
            } if super::find_array_number(function_place) == TAKE_INNER_FUNCTION => {
                take_slot_array(
                    slot_cells,
                    [changed_slot as usize, argument_slot as usize],
                    usize::from(call_bits >> super::INNER_PLACE_SHIFT),
                )
            }
            #[cfg(not(nphp_runtime))]
            CodeInstruction::ChangeArray {
                target_slot,
                changed_slot,
                argument_slot,
                argument_count,
                function_place,
                call_bits,
            } if call_bits & super::SPREAD_CHANGE_BIT == 0
                || is_written_join(super::find_array_number(function_place)) =>
            {
                change_item_array(
                    slot_cells,
                    [target_slot, changed_slot],
                    (argument_slot, argument_count),
                    (function_place, call_bits),
                )
            }
            CodeInstruction::StartWalk {
                list_slot,
                source_operand,
                is_moved,
            } => {
                let array_value = match source_operand {
                    ValueOperand::SlotValue(source_slot) if is_moved => {
                        let source_cell = &mut slot_cells[source_slot as usize];
                        if !matches!(source_cell, ScriptValue::ArrayItems(_)) {
                            return None;
                        }
                        source_cell.take_value()
                    }
                    _ => ScriptValue::ArrayItems(
                        find_container(slot_cells, constant_values, source_operand)?.clone(),
                    ),
                };
                slot_cells[list_slot as usize].write_over(array_value);
                slot_cells[list_slot as usize + 1].put_whole(0);
                true
            }
            CodeInstruction::CompareValues {
                comparison_operator,
                target_slot,
                left_operand,
                right_operand: ValueOperand::ConstantItem(right_index),
            } => {
                let ValueOperand::SlotValue(left_slot) = left_operand else {
                    return None;
                };
                let compare_result = compare_present_cells(
                    comparison_operator,
                    &slot_cells[left_slot as usize],
                    &constant_values[right_index as usize],
                )?;
                slot_cells[target_slot as usize].put_boolean(compare_result);
                true
            }
            // `(int)` of what never gives a message.
            CodeInstruction::CastValue {
                cast_kind: CastKind::IntegerNumber,
                target_slot,
                source_operand: ValueOperand::SlotValue(source_slot),
            } => {
                let integer_value = match &slot_cells[source_slot as usize] {
                    ScriptValue::BooleanValue(boolean_value) => i64::from(*boolean_value),
                    ScriptValue::IntegerNumber(integer_value) => *integer_value,
                    source_value @ ScriptValue::TextString(_) => {
                        let source_view = view_value(source_value)?;
                        match cast_value(
                            CastKind::IntegerNumber,
                            source_view,
                            &NoticeList::default(),
                        ) {
                            Some(ValueView::IntegerNumber(integer_value)) => integer_value,
                            _ => return None,
                        }
                    }
                    _ => return None,
                };
                slot_cells[target_slot as usize].put_whole(integer_value);
                true
            }
            // `(array)` of a number or a string: a list of it.
            CodeInstruction::CastValue {
                cast_kind: CastKind::ArrayItems,
                target_slot,
                source_operand,
            } => {
                let source_item = copy_operand_item(slot_cells, constant_values, source_operand)?;
                match source_item.view_value() {
                    ValueView::NullValue => return None,
                    _ if source_item.view_array().is_some() => return None,
                    _ => {}
                }
                let mut array_value = ArrayValue::create_with_room(false, 1)?;
                array_value.append_item(source_item).ok()?;
                slot_cells[target_slot as usize].put_array(array_value);
                true
            }
            CodeInstruction::ReadPath {
                target_slot,
                container_operand,
                read_kind,
                key_count,
            } => {
                let end_index = next_index + key_count as usize;
                return read_path_at(
                    slot_cells,
                    constant_values,
                    step_items.get(next_index..end_index)?,
                    (target_slot, container_operand, read_kind),
                )
                .then_some(end_index);
            }
            CodeInstruction::ChangePath {
                result_slot,
                container_slot,
                stored_operand,
                path_action,
                key_count,
                is_moved,
            } => {
                let end_index = next_index + key_count as usize;
                let path_steps = step_items.get(next_index..end_index)?;
                let is_done = if let [
                    RunInstruction::GeneralStep(CodeInstruction::PathKey { key_operand: None }),
                ] = path_steps
                    && path_action == PathAction::StoreValue
                    && result_slot == NO_RESULT_SLOT
                {
                    append_item_to(
                        slot_cells,
                        constant_values,
                        container_slot,
                        (stored_operand.find_operand(), is_moved),
                    )
                } else {
                    change_path_at(
                        slot_cells,
                        constant_values,
                        path_steps,
                        (container_slot, path_action),
                        (stored_operand, is_moved, result_slot),
                    )
                };
                return is_done.then_some(end_index);
            }
            _ => false,
        },
        _ => false,
    };
    is_done.then_some(next_index)
}

/// [`CodeInstruction::SpreadArray`] of an array.
#[inline(never)]
fn spread_items(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    code_instruction: CodeInstruction,
) -> bool {
    let CodeInstruction::SpreadArray {
        target_slot,
        source_operand,
        later_count,
        is_call,
    } = code_instruction
    else {
        return false;
    };
    let Some(source_array) = find_container(slot_cells, constant_values, source_operand).cloned()
    else {
        return false;
    };
    if is_call && source_array.find_view().has_references() {
        return false;
    }
    let ScriptValue::ArrayItems(array_value) = &mut slot_cells[target_slot as usize] else {
        return false;
    };
    // A failure leaves some elements: the general step starts with them,
    // and fails too.
    array_value
        .add_spread(source_array.find_view(), later_count as usize)
        .is_ok()
}

/// An array with no element for the steps from `next_index` that make one
/// in `target_slot`, in the block of the array the variable it goes to
/// holds: when they add the elements with no message, and none reads that
/// variable.
#[cfg(not(nphp_runtime))]
#[cfg_attr(nphp_borrows_lists, inline(never))]
#[cfg_attr(not(nphp_borrows_lists), inline(always))]
fn remake_array(
    slot_cells: &mut [ScriptValue],
    target_slot: u32,
    (step_items, next_index): (&[RunInstruction], usize),
    array_shape: (bool, usize),
) -> Option<ArrayValue> {
    let step_items = step_items.get(next_index..)?;
    let is_plain_key = |key_operand: ValueOperand| match key_operand {
        ValueOperand::SlotValue(key_slot) => matches!(
            slot_cells[key_slot as usize],
            ScriptValue::IntegerNumber(_) | ScriptValue::TextString(_)
        ),
        _ => true,
    };
    let mut step_index = 0;
    let kept_slot = loop {
        match *step_items.get(step_index)? {
            RunInstruction::ItemStep(CodeInstruction::AddElement {
                target_slot: element_target,
                source_operand,
                key_operand,
                ..
            }) if element_target == target_slot
                && key_operand.is_none_or(is_plain_key)
                && !matches!(source_operand, ValueOperand::SlotValue(source_slot)
                    if matches!(slot_cells[source_slot as usize], ScriptValue::NoValue)) => {}
            RunInstruction::ItemStep(CodeInstruction::MoveValue {
                target_slot: kept_slot,
                source_slot,
            }) if source_slot == target_slot => break kept_slot,
            _ => return None,
        }
        step_index += 1;
    };
    let reads_kept = step_items[..step_index].iter().any(|add_step| {
        matches!(*add_step, RunInstruction::ItemStep(CodeInstruction::AddElement {
            source_operand, key_operand, ..
        }) if source_operand == ValueOperand::SlotValue(kept_slot)
            || key_operand == Some(ValueOperand::SlotValue(kept_slot)))
    });
    if reads_kept {
        return None;
    }
    // `[key => value]` has room for its one element here.
    let (is_table, room_count) = array_shape;
    let kept_item = &mut slot_cells[kept_slot as usize];
    ArrayValue::create_over(kept_item, (is_table, room_count.max(1)))
}

/// Adds the elements of the steps that follow [`CodeInstruction::StartArray`]
/// to its array, up to one that is not a usual case, and moves the array
/// where the step after them does: the index of the step to go on at.
#[inline(always)]
fn make_array(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    (mut array_value, target_slot): (ArrayValue, u32),
    (step_items, mut step_index): (&[RunInstruction], usize),
) -> usize {
    while let Some(&RunInstruction::ItemStep(code_instruction)) = step_items.get(step_index) {
        match code_instruction {
            CodeInstruction::AddElement {
                target_slot: element_target,
                source_operand,
                key_operand,
                is_moved,
            } if element_target == target_slot => {
                if let ValueOperand::SlotValue(source_slot) = source_operand
                    && matches!(slot_cells[source_slot as usize], ScriptValue::NoValue)
                {
                    break;
                }
                let add_result = match key_operand {
                    None => with_stored_item!(
                        (slot_cells, constant_values, source_operand),
                        keep_array(slot_cells, target_slot, array_value, step_index),
                        |stored_item| array_value.append_item(stored_item)
                    ),
                    Some(key_operand) => with_stored_item!(
                        (slot_cells, constant_values, source_operand),
                        keep_array(slot_cells, target_slot, array_value, step_index),
                        |stored_item| {
                            let key_place = (&*slot_cells, constant_values, key_operand);
                            match add_plain_item(&mut array_value, key_place, stored_item) {
                                Ok(()) => Ok(()),
                                Err(stored_item) => {
                                    let Some(array_key) =
                                        find_operand_key(slot_cells, constant_values, key_operand)
                                    else {
                                        break;
                                    };
                                    array_value.set_item(
                                        array_key,
                                        || {
                                            create_step_text(
                                                slot_cells,
                                                constant_values,
                                                key_operand,
                                                array_key,
                                            )
                                        },
                                        stored_item,
                                    )
                                }
                            }
                        }
                    ),
                };
                if add_result.is_err() {
                    break;
                }
                release_moved(slot_cells, (source_operand, is_moved));
            }
            CodeInstruction::SetPlace {
                target_slot: element_target,
                source_operand,
                place_index,
                is_moved,
            } if element_target == target_slot => {
                if let ValueOperand::SlotValue(source_slot) = source_operand
                    && matches!(slot_cells[source_slot as usize], ScriptValue::NoValue)
                {
                    break;
                }
                let set_result = with_stored_item!(
                    (slot_cells, constant_values, source_operand),
                    keep_array(slot_cells, target_slot, array_value, step_index),
                    |stored_item| array_value.replace_item(place_index as usize, stored_item)
                );
                if set_result.is_err() {
                    break;
                }
                release_moved(slot_cells, (source_operand, is_moved));
            }
            CodeInstruction::MoveValue {
                target_slot: moved_target,
                source_slot,
            } if source_slot == target_slot => {
                slot_cells[moved_target as usize].put_array(array_value);
                return step_index + 1;
            }
            _ => break,
        }
        step_index += 1;
    }
    slot_cells[target_slot as usize].put_array(array_value);
    step_index
}

/// The key a value is, when it is one with no message.
#[inline(always)]
pub(super) fn find_plain_key(key_value: &ScriptValue) -> Option<ArrayKey<'_>> {
    match key_value {
        ScriptValue::IntegerNumber(key_number) => Some(ArrayKey::WholeNumber(*key_number)),
        ScriptValue::TextString(key_text) => Some(find_text_key(key_text.find_bytes())),
        _ => None,
    }
}

#[inline(always)]
fn find_operand_key<'value>(
    slot_cells: &'value [ScriptValue],
    constant_values: ConstantValues<'value>,
    key_operand: ValueOperand,
) -> Option<ArrayKey<'value>> {
    match key_operand {
        ValueOperand::ConstantValue(key_number) => Some(ArrayKey::WholeNumber(key_number)),
        ValueOperand::SlotValue(key_slot) => find_plain_key(&slot_cells[key_slot as usize]),
        ValueOperand::ConstantItem(key_index) => {
            find_plain_key(&constant_values[key_index as usize])
        }
    }
}

/// The key of a path's step.
#[derive(Clone, Copy)]
enum StepKey<'value> {
    /// `[]`.
    NextPlace,
    PlainKey(ArrayKey<'value>),
    /// A string written in the script.
    WrittenText(KnownKey, ArrayKey<'value>),
}

impl<'value> StepKey<'value> {
    /// The key, when it is a plain one.
    #[inline(always)]
    fn find_key(
        slot_cells: &'value [ScriptValue],
        constant_values: ConstantValues<'value>,
        path_step: &RunInstruction,
    ) -> Option<StepKey<'value>> {
        match *path_step {
            RunInstruction::GeneralStep(CodeInstruction::PathKey { key_operand: None }) => {
                Some(StepKey::NextPlace)
            }
            RunInstruction::GeneralStep(CodeInstruction::PathKey {
                key_operand: Some(key_operand),
            }) => find_operand_key(slot_cells, constant_values, key_operand).map(StepKey::PlainKey),
            RunInstruction::KnownPathKey(known_key) => {
                match &constant_values[known_key.constant_index as usize] {
                    ScriptValue::TextString(key_text) => Some(StepKey::WrittenText(
                        known_key,
                        ArrayKey::TextKey(key_text.find_bytes()),
                    )),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    #[inline(always)]
    fn find_place(
        self,
        constant_values: ConstantValues<'_>,
        array_view: ArrayView<'_>,
    ) -> Option<usize> {
        match self {
            StepKey::NextPlace => None,
            StepKey::PlainKey(array_key) => array_view.find_key_place(array_key),
            StepKey::WrittenText(known_key, _) => known_key.find_place(constant_values, array_view),
        }
    }
}

/// The string an array keeps of a key: that of the value it comes from,
/// once more.
#[inline(always)]
fn create_step_text(
    slot_cells: &[ScriptValue],
    constant_values: ConstantValues<'_>,
    key_operand: ValueOperand,
    array_key: ArrayKey<'_>,
) -> Option<KeyText> {
    let ArrayKey::TextKey(key_bytes) = array_key else {
        return None;
    };
    let key_value = match key_operand {
        ValueOperand::SlotValue(key_slot) => &slot_cells[key_slot as usize],
        ValueOperand::ConstantItem(key_index) => &constant_values[key_index as usize],
        ValueOperand::ConstantValue(_) => return None,
    };
    match key_value {
        ScriptValue::TextString(key_text) => create_key_text(key_text),
        _ => create_text_key(key_bytes),
    }
}

/// The value of an operand once more, as an array keeps it; `None` for a
/// variable with none.
#[inline(always)]
fn copy_operand_item(
    slot_cells: &[ScriptValue],
    constant_values: ConstantValues<'_>,
    stored_operand: ValueOperand,
) -> Option<ItemValue> {
    create_item(match stored_operand {
        ValueOperand::ConstantValue(stored_number) => ScriptValue::IntegerNumber(stored_number),
        ValueOperand::ConstantItem(stored_index) => constant_values[stored_index as usize].clone(),
        ValueOperand::SlotValue(stored_slot) => match &slot_cells[stored_slot as usize] {
            ScriptValue::NoValue => return None,
            // The most usual one, with no call.
            &ScriptValue::IntegerNumber(stored_number) => ScriptValue::IntegerNumber(stored_number),
            stored_value => stored_value.clone(),
        },
    })
}

/// `$container[<key>] = <a string made for it>`, where the element is a
/// short string: the two change places, so the new string is not counted
/// once more and let go of, and the old one waits in the temporary slot
/// for the next string made there, which is written over it when nothing
/// else holds it, with no memory asked for. The old string is kept a
/// little longer than it would be, which is why it must be a short one.
/// `false`, with nothing changed but the array made the variable's own,
/// for anything else. `find_place` gives the element's place once the
/// array is the variable's own.
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn swap_moved_text(
    slot_cells: &mut [ScriptValue],
    (container_slot, stored_slot): (u32, u32),
    find_place: impl FnOnce(&[ScriptValue], ArrayView<'_>) -> Option<usize>,
) -> bool {
    let (container_place, stored_place) = (container_slot as usize, stored_slot as usize);
    if !matches!(
        slot_cells.get(stored_place),
        Some(ScriptValue::TextString(_))
    ) {
        return false;
    }
    let Some(ScriptValue::ArrayItems(array_value)) = slot_cells.get_mut(container_place) else {
        return false;
    };
    if array_value.make_own().is_err() {
        return false;
    }
    let Some(ScriptValue::ArrayItems(array_value)) = slot_cells.get(container_place) else {
        return false;
    };
    let Some(item_place) = find_place(slot_cells, array_value.find_view()) else {
        return false;
    };
    let Ok([ScriptValue::ArrayItems(array_value), stored_value]) =
        slot_cells.get_disjoint_mut([container_place, stored_place])
    else {
        return false;
    };
    let held_item = array_value.find_place_mut(item_place);
    match held_item {
        ScriptValue::TextString(held_text) if held_text.is_short_text() => {}
        _ => return false,
    }
    core::mem::swap(held_item, stored_value);
    true
}

/// A compiled program's arrays keep values of their own kind: no swap.
#[cfg(nphp_runtime)]
#[inline(always)]
fn swap_moved_text(
    _slot_cells: &mut [ScriptValue],
    _slot_pair: (u32, u32),
    _find_place: impl FnOnce(&[ScriptValue], ArrayView<'_>) -> Option<usize>,
) -> bool {
    false
}

/// Lets go of a temporary value an array has now.
#[inline(always)]
fn release_moved(slot_cells: &mut [ScriptValue], (operand, is_moved): (ValueOperand, bool)) {
    if is_moved && let ValueOperand::SlotValue(moved_slot) = operand {
        let moved_cell = &mut slot_cells[moved_slot as usize];
        // A whole number holds nothing, and the next one is written over
        // it sooner than over no value.
        if !matches!(moved_cell, ScriptValue::IntegerNumber(_)) {
            moved_cell.put_unset();
        }
    }
}

#[inline(always)]
fn find_container<'value>(
    slot_cells: &'value [ScriptValue],
    constant_values: ConstantValues<'value>,
    container_operand: ValueOperand,
) -> Option<&'value ArrayValue> {
    let container_value = match container_operand {
        ValueOperand::SlotValue(container_slot) => &slot_cells[container_slot as usize],
        ValueOperand::ConstantItem(container_index) => &constant_values[container_index as usize],
        ValueOperand::ConstantValue(_) => return None,
    };
    match container_value {
        ScriptValue::ArrayItems(array_value) => Some(array_value),
        _ => None,
    }
}

/// An array's value as the interpreter's own, in its halves; `None` past a
/// memory limit.
#[inline(always)]
fn split_item(item_value: &ItemValue) -> Option<SplitValue> {
    #[cfg(not(nphp_runtime))]
    return Some(SplitValue::copy_value(item_value));
    #[cfg(nphp_runtime)]
    read_item(item_value).map(SplitValue::create_split)
}

/// What a read gives of the element it found, or of none.
#[inline(always)]
fn give_found_item(
    found_item: Option<&ItemValue>,
    read_kind: OffsetReadKind,
) -> Option<Result<i64, SplitValue>> {
    let found_value = match found_item {
        Some(item_value) if let Some(found_number) = item_value.read_whole() => {
            return Some(Ok(found_number));
        }
        // `isset` and `empty` ask only whether an array has elements.
        Some(item_value)
            if read_kind.is_test()
                && let Some(array_view) = item_value.view_array() =>
        {
            Some(SplitValue::create_split(ScriptValue::BooleanValue(
                array_view.count_elements() != 0,
            )))
        }
        Some(item_value) => split_item(item_value),
        None if read_kind.is_quiet() => Some(SplitValue::create_split(ScriptValue::NullValue)),
        None => None,
    };
    found_value.map(Err)
}

/// `target = <container>[<key>]`.
#[inline(always)]
fn read_item_at(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    (target_slot, container_operand, key_operand): (u32, ValueOperand, ValueOperand),
    read_kind: OffsetReadKind,
) -> bool {
    let Some(array_value) = find_container(slot_cells, constant_values, container_operand) else {
        return false;
    };
    let Some(array_key) = find_operand_key(slot_cells, constant_values, key_operand) else {
        return false;
    };
    let found_item = array_value.find_view().find_item(array_key);
    let Some(found_value) = give_found_item(found_item, read_kind) else {
        return false;
    };
    write_found_item(slot_cells, target_slot, found_value);
    true
}

/// `target = <container>[<key>][<key>]...`, when each array on the way is
/// there.
#[inline(never)]
pub(super) fn read_path_at(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    path_steps: &[RunInstruction],
    (target_slot, container_operand, read_kind): (u32, ValueOperand, OffsetReadKind),
) -> bool {
    let Some(array_value) = find_container(slot_cells, constant_values, container_operand) else {
        return false;
    };
    let mut array_view = array_value.find_view();
    let mut found_item = None;
    for (key_index, path_step) in path_steps.iter().enumerate() {
        let Some(step_key @ (StepKey::PlainKey(_) | StepKey::WrittenText(..))) =
            StepKey::find_key(slot_cells, constant_values, path_step)
        else {
            return false;
        };
        found_item = step_key
            .find_place(constant_values, array_view)
            .and_then(|item_place| array_view.find_place_value(item_place));
        if key_index + 1 < path_steps.len() {
            let Some(inner_view) = found_item.and_then(ItemValue::view_array) else {
                return false;
            };
            array_view = inner_view;
        }
    }
    let Some(found_value) = give_found_item(found_item, read_kind) else {
        return false;
    };
    write_found_item(slot_cells, target_slot, found_value);
    true
}

/// `$container[<key>] = <stored>`, with no use for the result.
#[inline(always)]
fn write_item_at(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    (container_slot, key_operand): (u32, ValueOperand),
    (stored_operand, is_moved): (ValueOperand, bool),
) -> bool {
    if !matches!(
        slot_cells[container_slot as usize],
        ScriptValue::ArrayItems(_)
    ) || find_operand_key(slot_cells, constant_values, key_operand).is_none()
    {
        return false;
    }
    let write_result = with_stored_item!(
        (slot_cells, constant_values, stored_operand),
        false,
        |stored_item| {
            let number_key;
            let (container_value, key_value) = match key_operand {
                ValueOperand::SlotValue(key_slot) => {
                    // Never the same slot: one has an array, the other a key.
                    let Ok([container_value, key_value]) =
                        slot_cells.get_disjoint_mut([container_slot as usize, key_slot as usize])
                    else {
                        return false;
                    };
                    (container_value, &*key_value)
                }
                ValueOperand::ConstantItem(key_index) => (
                    &mut slot_cells[container_slot as usize],
                    &constant_values[key_index as usize],
                ),
                ValueOperand::ConstantValue(key_number) => {
                    number_key = ScriptValue::IntegerNumber(key_number);
                    (&mut slot_cells[container_slot as usize], &number_key)
                }
            };
            let (ScriptValue::ArrayItems(array_value), Some(array_key)) =
                (container_value, find_plain_key(key_value))
            else {
                return false;
            };
            let create_text = || match (key_value, array_key) {
                (ScriptValue::TextString(key_text), _) => create_key_text(key_text),
                (_, ArrayKey::TextKey(key_bytes)) => create_text_key(key_bytes),
                _ => None,
            };
            array_value.set_item(array_key, create_text, stored_item)
        }
    );
    if write_result.is_err() {
        return false;
    }
    release_moved(slot_cells, (stored_operand, is_moved));
    true
}

/// `$container[] = <stored>`, with no use for the result.
#[inline(always)]
fn append_item_to(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    container_slot: u32,
    (stored_operand, is_moved): (ValueOperand, bool),
) -> bool {
    if !matches!(
        slot_cells[container_slot as usize],
        ScriptValue::ArrayItems(_)
    ) {
        return false;
    }
    let append_result = with_stored_item!(
        (slot_cells, constant_values, stored_operand),
        false,
        |stored_item| {
            let ScriptValue::ArrayItems(array_value) = &mut slot_cells[container_slot as usize]
            else {
                return false;
            };
            array_value.append_item(stored_item)
        }
    );
    if append_result.is_err() {
        return false;
    }
    release_moved(slot_cells, (stored_operand, is_moved));
    true
}

#[inline(always)]
fn count_items_of(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    target_slot: u32,
    (source_operand, is_moved): (ValueOperand, bool),
) -> bool {
    let Some(array_value) = find_container(slot_cells, constant_values, source_operand) else {
        return false;
    };
    let element_count = array_value.find_view().count_elements() as i64;
    release_moved(slot_cells, (source_operand, is_moved));
    slot_cells[target_slot as usize].put_whole(element_count);
    true
}

/// What [`change_path_at`] does where the path ends.
#[derive(Clone, Copy)]
enum LastChange<'value> {
    StoreItem,
    AddNumber(ValueView<'value>, PathAction),
    RemoveItem,
}

/// `$container[<key>][<key>]... = <stored>`, and the other changes of
/// plain numbers and strings there, when all that is on the way is there
/// or can be made.
#[inline(never)]
pub(super) fn change_path_at(
    slot_cells: &mut [ScriptValue],
    constant_values: ConstantValues<'_>,
    path_steps: &[RunInstruction],
    (container_slot, path_action): (u32, PathAction),
    (stored_operand, is_moved, result_slot): (StoredOperand, bool, u32),
) -> bool {
    // `unset($container[<whole number>])`: the key is no part of the
    // slots, so the array stays in its own.
    if path_action == PathAction::RemoveItem
        && result_slot == NO_RESULT_SLOT
        && let [path_step] = path_steps
        && let Some(key_number) = find_step_number(slot_cells, path_step)
    {
        let ScriptValue::ArrayItems(array_value) = &mut slot_cells[container_slot as usize] else {
            return false;
        };
        return array_value
            .remove_item(ArrayKey::WholeNumber(key_number))
            .is_ok();
    }
    if path_action.is_sharing() {
        // `$name = &$container[<whole number>]`, of an element there.
        #[cfg(not(nphp_runtime))]
        if path_action == PathAction::TakeReference
            && let [path_step] = path_steps
            && let Some(key_number) = find_step_number(slot_cells, path_step)
            && let ScriptValue::ArrayItems(array_value) =
                slot_cells[container_slot as usize].see_through_mut()
            && let Ok(Some(place_index)) =
                array_value.find_own_place(ArrayKey::WholeNumber(key_number))
            && let Some(shared_value) = array_value.share_place(place_index)
        {
            slot_cells[result_slot as usize].write_over(ScriptValue::SharedValue(shared_value));
            return true;
        }
        return false;
    }
    // A variable with no value is made an array by what is stored in it.
    let is_missing = match slot_cells[container_slot as usize] {
        ScriptValue::ArrayItems(_) => false,
        ScriptValue::NoValue if path_action == PathAction::StoreValue => true,
        _ => return false,
    };
    let source_item = if stored_operand == StoredOperand::NO_VALUE {
        ItemValue::NULL_VALUE
    } else {
        let source_operand = stored_operand.find_operand();
        match copy_operand_item(slot_cells, constant_values, source_operand) {
            Some(source_item) => source_item,
            None => return false,
        }
    };
    // Out of its slot while the keys are read from the others.
    let root_value = slot_cells[container_slot as usize].take_value();
    let mut root_item = if is_missing {
        ItemValue::NULL_VALUE
    } else {
        match create_item(root_value) {
            Some(root_item) => root_item,
            None => return false,
        }
    };
    let takes_result = result_slot != NO_RESULT_SLOT;
    let last_change = match path_action {
        PathAction::StoreValue => LastChange::StoreItem,
        PathAction::RemoveItem => LastChange::RemoveItem,
        _ => LastChange::AddNumber(source_item.view_value(), path_action),
    };
    let change_result = change_items_along(
        &mut root_item,
        (slot_cells, constant_values, path_steps),
        last_change,
        &source_item,
        takes_result,
    );
    // The first key may not have been a plain one.
    if (!is_missing || root_item.view_array().is_some())
        && let Some(root_value) = take_item(root_item)
    {
        slot_cells[container_slot as usize].write_over(root_value);
    }
    let Some(result_value) = change_result else {
        return false;
    };
    if stored_operand != StoredOperand::NO_VALUE {
        release_moved(slot_cells, (stored_operand.find_operand(), is_moved));
    }
    if takes_result {
        slot_cells[result_slot as usize].write_over(result_value);
    }
    true
}

/// The walk of [`change_path_at`]: its result, `null` when none is asked.
#[inline(always)]
fn change_items_along(
    root_item: &mut ItemValue,
    (slot_cells, constant_values, path_steps): (
        &[ScriptValue],
        ConstantValues<'_>,
        &[RunInstruction],
    ),
    last_change: LastChange<'_>,
    source_item: &ItemValue,
    takes_result: bool,
) -> Option<ScriptValue> {
    let is_storing = matches!(last_change, LastChange::StoreItem);
    let mut current_item = root_item;
    let (last_step, outer_steps) = path_steps.split_last()?;
    for path_step in outer_steps {
        let step_key = StepKey::find_key(slot_cells, constant_values, path_step)?;
        current_item = open_step_item(
            current_item,
            (slot_cells, constant_values),
            (path_step, step_key),
            is_storing,
        )?;
    }
    let last_key = StepKey::find_key(slot_cells, constant_values, last_step)?;
    match last_change {
        LastChange::StoreItem => {
            let result_value = if takes_result {
                read_item(source_item)?
            } else {
                ScriptValue::NullValue
            };
            let last_array = open_array(current_item)?;
            match last_key {
                StepKey::NextPlace => last_array.append_item(source_item.clone()).ok()?,
                StepKey::PlainKey(array_key) | StepKey::WrittenText(_, array_key) => match last_key
                    .find_place(constant_values, last_array.find_view())
                {
                    Some(item_place) => last_array
                        .replace_item(item_place, source_item.clone())
                        .ok()?,
                    None => {
                        let key_operand = find_step_operand(last_step)?;
                        let key_text =
                            create_step_text(slot_cells, constant_values, key_operand, array_key);
                        last_array
                            .insert_item(array_key, key_text, source_item.clone())
                            .ok()?;
                    }
                },
            }
            Some(result_value)
        }
        LastChange::RemoveItem => {
            let (StepKey::PlainKey(array_key) | StepKey::WrittenText(_, array_key)) = last_key
            else {
                return None;
            };
            current_item.find_array_mut()?.remove_item(array_key).ok()?;
            Some(ScriptValue::NullValue)
        }
        LastChange::AddNumber(source_view, path_action) => {
            let last_array = current_item.find_array_mut()?;
            let item_place = last_key.find_place(constant_values, last_array.find_view())?;
            last_array.make_own().ok()?;
            let changed_item = last_array.find_place_mut(item_place);
            change_item_quickly(changed_item, path_action, source_view, takes_result)
        }
    }
}

/// The whole number a path's step has as its key, written in the script
/// or held by a variable; `None` for any other key.
#[inline(always)]
fn find_step_number(slot_cells: &[ScriptValue], path_step: &RunInstruction) -> Option<i64> {
    match *path_step {
        RunInstruction::GeneralStep(CodeInstruction::PathKey {
            key_operand: Some(ValueOperand::ConstantValue(key_number)),
        }) => Some(key_number),
        RunInstruction::GeneralStep(CodeInstruction::PathKey {
            key_operand: Some(ValueOperand::SlotValue(key_slot)),
        }) => match slot_cells.get(key_slot as usize)? {
            ScriptValue::IntegerNumber(key_number) => Some(*key_number),
            _ => None,
        },
        _ => None,
    }
}

fn find_step_operand(path_step: &RunInstruction) -> Option<ValueOperand> {
    match *path_step {
        RunInstruction::GeneralStep(CodeInstruction::PathKey { key_operand }) => key_operand,
        RunInstruction::KnownPathKey(known_key) => {
            Some(ValueOperand::ConstantItem(known_key.constant_index))
        }
        _ => None,
    }
}

/// The array a value is, or a new one in the place of `null`.
#[inline(always)]
fn open_array(current_item: &mut ItemValue) -> Option<&mut ArrayValue> {
    if current_item.view_array().is_none() {
        if current_item.is_unset() || current_item.view_value() != ValueView::NullValue {
            return None;
        }
        *current_item = ItemValue::create_array(ArrayValue::create_empty());
    }
    current_item.find_array_mut()
}

/// The element a path goes on in, its array the caller's own: made when it
/// isn't there and the path stores a value.
#[inline(always)]
fn open_step_item<'item>(
    current_item: &'item mut ItemValue,
    (slot_cells, constant_values): (&[ScriptValue], ConstantValues<'_>),
    (path_step, step_key): (&RunInstruction, StepKey<'_>),
    is_storing: bool,
) -> Option<&'item mut ItemValue> {
    let current_array = if is_storing {
        open_array(current_item)?
    } else {
        current_item.find_array_mut()?
    };
    let (StepKey::PlainKey(array_key) | StepKey::WrittenText(_, array_key)) = step_key else {
        return if is_storing {
            current_array.open_next_item().ok()
        } else {
            None
        };
    };
    let item_place = match step_key.find_place(constant_values, current_array.find_view()) {
        Some(item_place) => {
            current_array.make_own().ok()?;
            item_place
        }
        None if is_storing => {
            let key_operand = find_step_operand(path_step)?;
            let key_text = create_step_text(slot_cells, constant_values, key_operand, array_key);
            current_array
                .insert_item(array_key, key_text, ItemValue::NULL_VALUE)
                .ok()?
        }
        None => return None,
    };
    Some(current_array.find_place_mut(item_place))
}

/// `++`, `--`, `.=`, `+=`, `-=`, `*=` and `/=` on a plain number or a
/// string.
#[inline(always)]
fn change_item_quickly(
    changed_item: &mut ItemValue,
    path_action: PathAction,
    source_view: ValueView<'_>,
    takes_result: bool,
) -> Option<ScriptValue> {
    let mut gives_old = false;
    let new_number = match path_action {
        PathAction::ComputeNumber(arithmetic_operator) => {
            match (changed_item.view_value(), source_view) {
                (
                    left_view @ (ValueView::IntegerNumber(_) | ValueView::FloatNumber(_)),
                    ValueView::IntegerNumber(_) | ValueView::FloatNumber(_),
                ) => compute_plain_numbers(arithmetic_operator, left_view, source_view)?,
                _ => return None,
            }
        }
        PathAction::StepValue {
            step_direction,
            gives_old: is_old,
        } => {
            let ValueView::IntegerNumber(whole_number) = changed_item.view_value() else {
                return None;
            };
            gives_old = is_old;
            NumberValue::IntegerNumber(whole_number.checked_add(match step_direction {
                StepDirection::StepUp => 1,
                StepDirection::StepDown => -1,
            })?)
        }
        PathAction::JoinText => {
            let ValueView::TextBytes(added_bytes) = source_view else {
                return None;
            };
            if takes_result || !changed_item.append_text(added_bytes) {
                return None;
            }
            return Some(ScriptValue::NullValue);
        }
        PathAction::StoreValue
        | PathAction::RemoveItem
        | PathAction::MovePointer(_)
        | PathAction::TakeReference
        | PathAction::StoreReference => {
            return None;
        }
    };
    let new_item = ItemValue::create_number(new_number);
    let result_value = match (takes_result, gives_old) {
        (false, _) => ScriptValue::NullValue,
        (true, true) => read_item(changed_item)?,
        (true, false) => read_item(&new_item)?,
    };
    changed_item.write_over(new_item);
    Some(result_value)
}
