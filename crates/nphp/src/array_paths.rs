//! Changing what is inside an array (epic 18, #128): `$list['a'][] = 1`,
//! `$list['a']['b']++`, `.=`, `unset($list['a']['b'])`, written once for
//! both modes. A path is a variable and its keys, from the outside in; an
//! array that isn't there yet is made on the way, and every message comes
//! in PHP's order: a key's variable is read when its array is looked in,
//! and the value written last.

use crate::array_blocks::{ArrayFailure, ArrayKey, ArrayValue, ArrayView};
use crate::array_items::{ItemValue, KeyText};
use crate::php_messages::NoticeList;
use crate::value_rules::{
    ArithmeticOperator, KeyUse, NumberValue, OffsetReadKind, OffsetRefusal, OperationFailure,
    PointerUse, StepDirection, StepOutcome, UnsetStep, ValueBuffer, ValueView, check_new_array,
    check_unset_offset, combine_text_bytes, compute_arithmetic, compute_plain_numbers,
    find_array_key, find_text_offset, format_value, increment_text, is_text_operation,
    measure_text_operation, step_value,
};

/// What is done where a path ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathAction {
    /// `= <value>`: the result is what is written.
    StoreValue,
    /// `++` and `--`: the result is the value before, or after.
    StepValue {
        step_direction: StepDirection,
        gives_old: bool,
    },
    /// `.= <value>`.
    JoinText,
    /// `+= <value>` and the other operators of numbers.
    ComputeNumber(ArithmeticOperator),
    /// `unset(...)`.
    RemoveItem,
    /// `next(...)` and the others that move an array's own pointer: the
    /// result is the element it is at then.
    MovePointer(PointerUse),
    /// `&$list[...]`: the result is a use of the reference the element is
    /// made (`null` when there is none).
    TakeReference,
    /// `$list[...] = &<other>`: the value is a reference.
    StoreReference,
}

/// The number of [`PathAction::TakeReference`], and of
/// [`PathAction::StoreReference`].
const REFERENCE_NUMBERS: [u8; 2] = [3, 63];

/// The number of `next` among the actions, after those of the operators.
const FIRST_POINTER_NUMBER: u8 = 64;

impl PathAction {
    /// The number compiled code gives for an action.
    #[cfg_attr(nphp_runtime, allow(dead_code))]
    pub fn find_number(self) -> u8 {
        match self {
            PathAction::StoreValue => 0,
            PathAction::JoinText => 1,
            PathAction::RemoveItem => 2,
            PathAction::TakeReference => REFERENCE_NUMBERS[0],
            PathAction::StoreReference => REFERENCE_NUMBERS[1],
            PathAction::StepValue {
                step_direction,
                gives_old,
            } => 4 + 2 * u8::from(step_direction == StepDirection::StepDown) + u8::from(gives_old),
            PathAction::ComputeNumber(arithmetic_operator) => 8 + arithmetic_operator as u8,
            PathAction::MovePointer(pointer_use) => FIRST_POINTER_NUMBER + pointer_use as u8,
        }
    }

    /// The action of a number.
    #[cfg_attr(not(nphp_runtime), allow(dead_code))]
    pub fn find_action(action_number: u8) -> PathAction {
        match action_number {
            1 => PathAction::JoinText,
            2 => PathAction::RemoveItem,
            _ if action_number == REFERENCE_NUMBERS[0] => PathAction::TakeReference,
            _ if action_number == REFERENCE_NUMBERS[1] => PathAction::StoreReference,
            4..=7 => PathAction::StepValue {
                step_direction: if action_number & 2 == 0 {
                    StepDirection::StepUp
                } else {
                    StepDirection::StepDown
                },
                gives_old: action_number & 1 != 0,
            },
            FIRST_POINTER_NUMBER.. => PointerUse::find_number(action_number - FIRST_POINTER_NUMBER)
                .map_or(PathAction::StoreValue, PathAction::MovePointer),
            8.. => ArithmeticOperator::find_operator(action_number - 8)
                .map_or(PathAction::StoreValue, PathAction::ComputeNumber),
            _ => PathAction::StoreValue,
        }
    }

    /// What PHP refuses to do to a string's character with it.
    fn find_refusal(self) -> OffsetRefusal {
        match self {
            PathAction::StepValue { .. } => OffsetRefusal::StepOffset,
            PathAction::MovePointer(_) | PathAction::TakeReference | PathAction::StoreReference => {
                OffsetRefusal::ReferenceOffset
            }
            _ => OffsetRefusal::CombineOffset,
        }
    }

    /// Whether the value there is read before it is written, so that a key
    /// that isn't there warns.
    fn is_reading(self) -> bool {
        !matches!(
            self,
            PathAction::StoreValue
                | PathAction::MovePointer(_)
                | PathAction::TakeReference
                | PathAction::StoreReference
        )
    }

    /// Whether it is the element itself that it is about, not its value.
    #[inline(always)]
    pub fn is_sharing(self) -> bool {
        matches!(self, PathAction::TakeReference | PathAction::StoreReference)
    }
}

/// What a mode gives the walk along a path: the keys and the value, read
/// when they are needed (a variable with no value warns then), and a place
/// for PHP's messages and the result.
pub trait PathReader<'value> {
    type PathFailure;

    /// Where the rules put their notices.
    fn find_notices(&self) -> &NoticeList;
    /// Puts those given so far among the messages, in their turn.
    fn keep_notices(&mut self);
    fn fail_operation(&mut self, operation_failure: OperationFailure) -> Self::PathFailure;
    /// PHP's TypeError for `next` and the others of a value that is no
    /// array, with the call's own frame.
    fn refuse_pointer(
        &mut self,
        pointer_use: PointerUse,
        given_item: &ItemValue,
    ) -> Self::PathFailure;
    /// The key of a level; `None` for `[]`.
    fn read_key(&mut self, key_index: usize) -> Option<ValueView<'value>>;
    /// The string of a level's key, to keep in an array; `None` past a
    /// memory limit.
    fn create_key_text(&mut self, key_index: usize, key_bytes: &[u8]) -> Option<KeyText>;
    fn warn_missing_key(&mut self, array_key: ArrayKey<'_>);
    fn warn_illegal_key(&mut self, key_bytes: &[u8]);
    /// `unset($name['a'])` of a variable with no value.
    fn warn_missing_root(&mut self);
    /// The value written, or on the right of an operator.
    fn view_source(&mut self) -> ValueView<'value>;
    /// The same, as an array keeps it; `None` past a memory limit.
    fn copy_source(&mut self) -> Option<ItemValue>;
    /// Takes the result, when the script uses it.
    fn give_result(&mut self, result_item: &ItemValue) -> Result<(), Self::PathFailure>;
    /// Takes the result of writing a string's character; `None`: `null`.
    fn give_character(&mut self, text_byte: Option<u8>) -> Result<(), Self::PathFailure>;
}

/// The element of an array at the key a value gives, and that key.
/// `read_kind` is that of the last key of a path; the caller warns of one
/// that isn't there.
#[inline(always)]
pub fn find_read_item<'array, 'key>(
    array_view: ArrayView<'array>,
    key_view: ValueView<'key>,
    read_kind: OffsetReadKind,
    notice_list: &NoticeList,
) -> Result<(ArrayKey<'key>, Option<&'array ItemValue>), OperationFailure> {
    let key_use = if read_kind == OffsetReadKind::PresentTest {
        KeyUse::PresentTest
    } else {
        KeyUse::PlainKey
    };
    let array_key = find_array_key(key_view, key_use, notice_list)?;
    Ok((array_key, array_view.find_item(array_key)))
}

/// `(array)` of anything but an array: an array of the value, empty for
/// `null`; `None` past a memory limit.
pub fn cast_to_array(item_value: ItemValue) -> Option<ArrayValue> {
    if item_value.view_value() == ValueView::NullValue {
        return Some(ArrayValue::create_empty());
    }
    let mut array_value = ArrayValue::create_with_room(false, 1)?;
    array_value.append_item(item_value).ok()?;
    Some(array_value)
}

/// `$left + $right`: the left array with the elements of the right one
/// whose keys it doesn't have.
pub fn add_arrays(
    left_view: ArrayView<'_>,
    right_view: ArrayView<'_>,
) -> Result<ArrayValue, ArrayFailure> {
    if left_view.count_elements() != 0 {
        let mut sum_array = left_view.share_array();
        // PHP's copy of an array whose pointer is past its end starts
        // again at its first element.
        sum_array.leave_end()?;
        sum_array.add_missing(right_view)?;
        sum_array.split_unequal_copy()?;
        return Ok(sum_array);
    }
    // PHP's sum is a copy of the left array, which for one with no
    // element is a new array with its next key, to which the elements of
    // the right one are added one by one. For a plain list that makes
    // the list itself, which is shared, not copied, when its own pointer
    // is at its first element, where that of a new array is.
    if right_view.is_fresh_list() && right_view.is_plain_list() {
        let mut sum_array = right_view.share_array();
        sum_array.split_unequal_copy()?;
        return Ok(sum_array);
    }
    if right_view.is_new_empty() && left_view.find_next_key() == right_view.find_next_key() {
        return Ok(right_view.share_array());
    }
    let mut sum_array = left_view
        .renew_empty()
        .ok_or(ArrayFailure::MemoryShortage)?;
    sum_array.add_missing(right_view)?;
    Ok(sum_array)
}

/// `$left += $right` for two arrays that aren't the same one: the
/// elements are added to the left array where it is when nothing else
/// holds it. PHP does the same for `$left = $left + $right` but when the
/// left array has no element: its sum is a new array then, where nphp
/// adds to the one the variable holds (a difference the overview lists).
pub fn add_to_array(
    left_array: &mut ArrayValue,
    right_view: ArrayView<'_>,
) -> Result<(), ArrayFailure> {
    if left_array.find_view().count_elements() == 0 && !left_array.is_unshared() {
        // PHP makes the array the variable's own first: a new array.
        *left_array = add_arrays(left_array.find_view(), right_view)?;
        return Ok(());
    }
    // PHP's copy of an array whose pointer is past its end starts again,
    // also when nothing is added to it.
    left_array.leave_end()?;
    left_array.add_missing(right_view)?;
    left_array.split_unequal_copy()
}

/// Walks along `key_count` keys (1 at least) from a variable's value, and
/// does what is asked where they end.
#[cfg_attr(nphp_borrows_lists, inline(never))]
pub fn change_path<'value, Reader: PathReader<'value>>(
    root_item: &mut ItemValue,
    key_count: usize,
    path_action: PathAction,
    path_reader: &mut Reader,
) -> Result<(), Reader::PathFailure> {
    if path_action == PathAction::RemoveItem {
        return remove_at_path(root_item, key_count, path_reader);
    }
    // A variable used with `&` is changed where its value is: the path may
    // come back to it (`$a[0] = &$a; $a[0][0][1] = 2;`).
    let mut current_item = root_item.see_through_mut();
    for key_index in 0..key_count {
        let is_last = key_index + 1 == key_count;
        if let ValueView::TextBytes(text_bytes) = current_item.view_value() {
            let text_length = text_bytes.len();
            return write_character_at(
                current_item,
                (key_index, is_last, text_length),
                path_action,
                path_reader,
            );
        }
        if current_item.view_array().is_none() {
            let container_view = (!current_item.is_unset()).then(|| current_item.view_value());
            let made_result = check_new_array(container_view, path_reader.find_notices());
            if let Err(operation_failure) = made_result {
                // `$number[$key] .= 'a'` reads the key first.
                if is_last
                    && matches!(
                        path_action,
                        PathAction::JoinText | PathAction::ComputeNumber(_)
                    )
                {
                    path_reader.read_key(key_index);
                }
                return Err(path_reader.fail_operation(operation_failure));
            }
            // Only a variable has no value at all.
            if current_item.is_unset() && path_action.is_reading() {
                path_reader.warn_missing_root();
            }
            path_reader.keep_notices();
            *current_item = ItemValue::create_array(ArrayValue::create_empty());
        }
        let Some(current_array) = current_item.find_array_mut() else {
            return Ok(());
        };
        let Some(key_view) = path_reader.read_key(key_index) else {
            if is_last && path_action == PathAction::StoreValue {
                let stored_item = copy_path_source(path_reader)?;
                path_reader.give_result(&stored_item)?;
                return current_array
                    .append_item(stored_item)
                    .map_err(|array_failure| path_reader.fail_operation(array_failure.into()));
            }
            if is_last && path_action.is_sharing() {
                let item_place = current_array
                    .open_next_place()
                    .map_err(|array_failure| path_reader.fail_operation(array_failure.into()))?;
                return share_element((current_array, item_place), path_action, path_reader);
            }
            current_item = current_array
                .open_next_item()
                .map_err(|array_failure| path_reader.fail_operation(array_failure.into()))?;
            continue;
        };
        let array_key = find_array_key(key_view, KeyUse::PlainKey, path_reader.find_notices())
            .map_err(|operation_failure| path_reader.fail_operation(operation_failure))?;
        path_reader.keep_notices();
        if is_last && path_action == PathAction::StoreValue {
            let stored_item = copy_path_source(path_reader)?;
            path_reader.give_result(&stored_item)?;
            return current_array
                .set_item(
                    array_key,
                    || create_kept_text(path_reader, key_index, array_key),
                    stored_item,
                )
                .map_err(|array_failure| path_reader.fail_operation(array_failure.into()));
        }
        let own_place = current_array
            .find_own_place(array_key)
            .map_err(|array_failure| path_reader.fail_operation(array_failure.into()))?;
        let item_place = match own_place {
            Some(item_place) => item_place,
            None => {
                if path_action.is_reading() {
                    path_reader.warn_missing_key(array_key);
                }
                let key_text = create_kept_text(path_reader, key_index, array_key);
                current_array
                    .insert_item(array_key, key_text, ItemValue::NULL_VALUE)
                    .map_err(|array_failure| path_reader.fail_operation(array_failure.into()))?
            }
        };
        if is_last && path_action.is_sharing() {
            return share_element((current_array, item_place), path_action, path_reader);
        }
        current_item = current_array.find_place_mut(item_place);
    }
    change_item(current_item, path_action, path_reader)
}

/// Makes an element of an array of the caller's own a reference and gives
/// one use of it, or puts the reference that is written there.
#[cold]
#[inline(never)]
fn share_element<'value, Reader: PathReader<'value>>(
    (current_array, item_place): (&mut ArrayValue, usize),
    path_action: PathAction,
    path_reader: &mut Reader,
) -> Result<(), Reader::PathFailure> {
    if path_action == PathAction::StoreReference {
        match copy_path_source(path_reader)?.take_reference() {
            Ok(shared_value) => current_array.write_reference(item_place, shared_value),
            // What a call gave, for a parameter by reference.
            Err(source_value) => {
                current_array
                    .find_place_mut(item_place)
                    .write_over(source_value);
            }
        }
        return Ok(());
    }
    match current_array.share_place(item_place) {
        Some(shared_value) => path_reader.give_result(&ItemValue::create_shared(shared_value)),
        None => Err(path_reader.fail_operation(ArrayFailure::MemoryShortage.into())),
    }
}

/// The string an array keeps of a key that is one.
fn create_kept_text<'value, Reader: PathReader<'value>>(
    path_reader: &mut Reader,
    key_index: usize,
    array_key: ArrayKey<'_>,
) -> Option<KeyText> {
    match array_key {
        ArrayKey::TextKey(key_bytes) => path_reader.create_key_text(key_index, key_bytes),
        ArrayKey::WholeNumber(_) => None,
    }
}

fn copy_path_source<'value, Reader: PathReader<'value>>(
    path_reader: &mut Reader,
) -> Result<ItemValue, Reader::PathFailure> {
    path_reader.copy_source().ok_or_else(|| {
        path_reader.fail_operation(OperationFailure::from(ArrayFailure::MemoryShortage))
    })
}

/// A path that goes on into a string: only `$text[<key>] = <value>` is
/// allowed.
#[cold]
#[inline(never)]
fn write_character_at<'value, Reader: PathReader<'value>>(
    text_item: &mut ItemValue,
    (key_index, is_last, text_length): (usize, bool, usize),
    path_action: PathAction,
    path_reader: &mut Reader,
) -> Result<(), Reader::PathFailure> {
    let Some(key_view) = path_reader.read_key(key_index) else {
        return Err(
            path_reader.fail_operation(OperationFailure::RefusedOffset(OffsetRefusal::AppendText))
        );
    };
    let text_offset = match find_text_offset(
        key_view,
        OffsetReadKind::PlainRead,
        path_reader.find_notices(),
    ) {
        Ok(Some(text_offset)) => text_offset,
        Ok(None) => return Ok(()),
        Err(operation_failure) => return Err(path_reader.fail_operation(operation_failure)),
    };
    path_reader.keep_notices();
    if let Some(illegal_key) = text_offset.illegal_key {
        path_reader.warn_illegal_key(illegal_key);
    }
    if !is_last || path_action != PathAction::StoreValue {
        let offset_refusal = if is_last {
            path_action.find_refusal()
        } else {
            OffsetRefusal::InsideOffset
        };
        return Err(path_reader.fail_operation(OperationFailure::RefusedOffset(offset_refusal)));
    }
    let Some(byte_offset) = text_offset.find_position(text_length) else {
        path_reader
            .find_notices()
            .add_notice(crate::php_messages::ValueNotice::IllegalOffset(
                text_offset.offset_value,
            ));
        path_reader.keep_notices();
        return path_reader.give_character(None);
    };
    let source_view = path_reader.view_source();
    let mut source_buffer = ValueBuffer::default();
    let source_text = format_value(source_view, &mut source_buffer, path_reader.find_notices());
    if source_text.len() > 1 {
        path_reader
            .find_notices()
            .add_notice(crate::php_messages::ValueNotice::FirstByteOnly);
    }
    let source_byte = source_text.first().copied();
    path_reader.keep_notices();
    let Some(text_byte) = source_byte else {
        return Err(path_reader.fail_operation(OperationFailure::EmptyOffsetText));
    };
    if !text_item.write_character(byte_offset, text_byte) {
        return Err(path_reader.fail_operation(crate::script_memory::find_text_failure()));
    }
    path_reader.give_character(Some(text_byte))
}

/// `++`, `--`, `.=`, `+=` and the others on a value an array holds.
fn change_item<'value, Reader: PathReader<'value>>(
    changed_item: &mut ItemValue,
    path_action: PathAction,
    path_reader: &mut Reader,
) -> Result<(), Reader::PathFailure> {
    if let PathAction::MovePointer(pointer_use) = path_action {
        let Some(moved_array) = changed_item.find_array_mut() else {
            return Err(path_reader.refuse_pointer(pointer_use, changed_item));
        };
        moved_array
            .move_pointer(pointer_use)
            .map_err(|array_failure| path_reader.fail_operation(array_failure.into()))?;
        let array_view = moved_array.find_view();
        return match array_view
            .find_pointed_place()
            .and_then(|item_place| array_view.find_place_value(item_place))
        {
            Some(pointed_item) => path_reader.give_result(pointed_item),
            None => path_reader.give_result(&ItemValue::create_boolean(false)),
        };
    }
    let change_result = match path_action {
        PathAction::StepValue {
            step_direction,
            gives_old,
        } => {
            if gives_old {
                path_reader.give_result(changed_item)?;
            }
            let step_result = step_item(changed_item, step_direction, path_reader.find_notices());
            path_reader.keep_notices();
            step_result.map(|_| !gives_old)
        }
        PathAction::JoinText => {
            let source_view = path_reader.view_source();
            join_item(changed_item, source_view, path_reader).map(|_| true)
        }
        PathAction::ComputeNumber(arithmetic_operator) => {
            let source_view = path_reader.view_source();
            let compute_result = compute_item(
                changed_item,
                arithmetic_operator,
                source_view,
                path_reader.find_notices(),
            );
            path_reader.keep_notices();
            compute_result.map(|_| true)
        }
        PathAction::StoreValue
        | PathAction::RemoveItem
        | PathAction::MovePointer(_)
        | PathAction::TakeReference
        | PathAction::StoreReference => Ok(false),
    };
    match change_result {
        Ok(true) => path_reader.give_result(changed_item),
        Ok(false) => Ok(()),
        Err(operation_failure) => Err(path_reader.fail_operation(operation_failure)),
    }
}

fn step_item(
    changed_item: &mut ItemValue,
    step_direction: StepDirection,
    notice_list: &NoticeList,
) -> Result<(), OperationFailure> {
    let new_item = match step_value(step_direction, changed_item.view_value(), notice_list) {
        StepOutcome::SteppedNumber(number_value) => ItemValue::create_number(number_value),
        StepOutcome::KeptValue => return Ok(()),
        StepOutcome::RefusedArray => return Err(OperationFailure::ArrayStep(step_direction)),
        StepOutcome::RefusedClosure => return Err(OperationFailure::ClosureStep(step_direction)),
        StepOutcome::IncrementedText => {
            let ValueView::TextBytes(text_bytes) = changed_item.view_value() else {
                return Ok(());
            };
            ItemValue::create_filled(text_bytes.len() + 1, |next_bytes| {
                increment_text(text_bytes, next_bytes)
            })
            .ok_or_else(crate::script_memory::find_text_failure)?
        }
    };
    changed_item.write_over(new_item);
    Ok(())
}

fn join_item<'value, Reader: PathReader<'value>>(
    changed_item: &mut ItemValue,
    source_view: ValueView<'_>,
    path_reader: &mut Reader,
) -> Result<(), OperationFailure> {
    let (mut left_buffer, mut right_buffer) = (ValueBuffer::default(), ValueBuffer::default());
    if let ValueView::TextBytes(_) = changed_item.view_value() {
        let right_text = format_value(source_view, &mut right_buffer, path_reader.find_notices());
        path_reader.keep_notices();
        if changed_item.append_text(right_text) {
            return Ok(());
        }
        return Err(crate::script_memory::find_text_failure());
    }
    let left_text = format_value(
        changed_item.view_value(),
        &mut left_buffer,
        path_reader.find_notices(),
    );
    let right_text = format_value(source_view, &mut right_buffer, path_reader.find_notices());
    let new_item = ItemValue::create_filled(left_text.len() + right_text.len(), |joined_bytes| {
        let (left_bytes, right_bytes) = joined_bytes.split_at_mut(left_text.len());
        left_bytes.copy_from_slice(left_text);
        right_bytes.copy_from_slice(right_text);
        left_text.len() + right_text.len()
    })
    .ok_or_else(crate::script_memory::find_text_failure)?;
    path_reader.keep_notices();
    changed_item.write_over(new_item);
    Ok(())
}

/// `$item = $item <operator> <source>`.
pub fn compute_item(
    changed_item: &mut ItemValue,
    arithmetic_operator: ArithmeticOperator,
    source_view: ValueView<'_>,
    notice_list: &NoticeList,
) -> Result<(), OperationFailure> {
    let left_view = changed_item.view_value();
    let new_item = if let Some(number_value) =
        compute_plain_numbers(arithmetic_operator, left_view, source_view)
    {
        ItemValue::create_number(number_value)
    } else if let (ArithmeticOperator::AddOperator, ValueView::ArrayItems(_)) =
        (arithmetic_operator, source_view)
        && let Some(changed_array) = changed_item.find_array_mut()
    {
        let ValueView::ArrayItems(source_array) = source_view else {
            return Ok(());
        };
        if changed_array.find_view() != source_array {
            add_to_array(changed_array, source_array)?;
        }
        return Ok(());
    } else {
        let left_view = changed_item.view_value();
        compute_other_values(arithmetic_operator, left_view, source_view, notice_list)?
    };
    changed_item.write_over(new_item);
    Ok(())
}

/// An operation that isn't one of two plain numbers, or two arrays.
fn compute_other_values(
    arithmetic_operator: ArithmeticOperator,
    left_view: ValueView<'_>,
    right_view: ValueView<'_>,
    notice_list: &NoticeList,
) -> Result<ItemValue, OperationFailure> {
    if let ValueView::TextBytes(left_bytes) = left_view
        && is_text_operation(arithmetic_operator, left_view, right_view)
    {
        let right_bytes = match right_view {
            ValueView::TextBytes(right_bytes) => right_bytes,
            _ => b"",
        };
        let result_length =
            measure_text_operation(arithmetic_operator, left_bytes.len(), right_bytes.len());
        return ItemValue::create_filled(result_length, |result_bytes| {
            combine_text_bytes(arithmetic_operator, left_bytes, right_bytes, result_bytes);
            result_length
        })
        .ok_or_else(crate::script_memory::find_text_failure);
    }
    compute_arithmetic(arithmetic_operator, left_view, right_view, notice_list)
        .map(|number_value: NumberValue| ItemValue::create_number(number_value))
}

/// `unset($list[<key>][<key>])`: what isn't there is left so, with no
/// warning but that of a variable with no value.
fn remove_at_path<'value, Reader: PathReader<'value>>(
    root_item: &mut ItemValue,
    key_count: usize,
    path_reader: &mut Reader,
) -> Result<(), Reader::PathFailure> {
    if root_item.is_unset() {
        path_reader.warn_missing_root();
    }
    let mut current_item = root_item.see_through_mut();
    for key_index in 0..key_count {
        let is_last = key_index + 1 == key_count;
        if current_item.view_array().is_none() {
            return check_other_unset(
                (!current_item.is_unset()).then(|| current_item.view_value()),
                (key_index, key_count),
                path_reader,
            );
        }
        let Some(current_array) = current_item.find_array_mut() else {
            return Ok(());
        };
        let key_view = path_reader
            .read_key(key_index)
            .unwrap_or(ValueView::NullValue);
        let key_use = if is_last {
            KeyUse::UnsetKey
        } else {
            KeyUse::PlainKey
        };
        let array_key = find_array_key(key_view, key_use, path_reader.find_notices())
            .map_err(|operation_failure| path_reader.fail_operation(operation_failure))?;
        path_reader.keep_notices();
        if is_last {
            return current_array
                .remove_item(array_key)
                .map_err(|array_failure| path_reader.fail_operation(array_failure.into()));
        }
        let own_place = current_array
            .find_own_place(array_key)
            .map_err(|array_failure| path_reader.fail_operation(array_failure.into()))?;
        let Some(item_place) = own_place else {
            current_array
                .renew_old_empty()
                .map_err(|array_failure| path_reader.fail_operation(array_failure.into()))?;
            // The keys left are only read.
            return check_other_unset(None, (key_index + 1, key_count), path_reader);
        };
        current_item = current_array.find_place_mut(item_place);
    }
    Ok(())
}

/// The keys of an `unset` from `key_index` on, in a value that is no array.
#[cold]
#[inline(never)]
fn check_other_unset<'value, Reader: PathReader<'value>>(
    container_view: Option<ValueView<'_>>,
    (key_index, key_count): (usize, usize),
    path_reader: &mut Reader,
) -> Result<(), Reader::PathFailure> {
    let container_view = container_view.unwrap_or(ValueView::NullValue);
    let is_last = key_index + 1 == key_count;
    let null_view = ValueView::NullValue;
    if !is_last {
        check_unset_offset(
            UnsetStep::OuterValue,
            container_view,
            null_view,
            path_reader.find_notices(),
        )
        .map_err(|operation_failure| path_reader.fail_operation(operation_failure))?;
        path_reader.keep_notices();
    }
    let key_view = path_reader.read_key(key_index).unwrap_or(null_view);
    let unset_step = if is_last {
        UnsetStep::LastOffset
    } else {
        UnsetStep::FirstOffset
    };
    check_unset_offset(
        unset_step,
        container_view,
        key_view,
        path_reader.find_notices(),
    )
    .map_err(|operation_failure| path_reader.fail_operation(operation_failure))?;
    path_reader.keep_notices();
    for later_index in key_index + 1..key_count {
        path_reader.read_key(later_index);
    }
    Ok(())
}
