//! Values between a compiled program's arrays and the interpreter for code
//! from `eval` in it: an array is the program's own block in both, so it
//! crosses as its address; a string is made again on the other side.

use crate::array_items::{ItemValue, KeyBlock, KeyText};
use crate::native_layout::{FALSE_TAG, FLOAT_TAG, INTEGER_TAG, TRUE_TAG};
use crate::script_value::{ScriptValue, TextValue};
use crate::value_cells::ValueCell;
use crate::value_rules::ValueView;

/// What the interpreter puts in an array: `None` past a memory limit.
pub fn create_item(script_value: ScriptValue) -> Option<ItemValue> {
    let (cell_tag, cell_payload) = match script_value {
        ScriptValue::NoValue => return Some(ItemValue::NO_VALUE),
        ScriptValue::NullValue => return Some(ItemValue::NULL_VALUE),
        ScriptValue::BooleanValue(false) => (FALSE_TAG, 0),
        ScriptValue::BooleanValue(true) => (TRUE_TAG, 0),
        ScriptValue::IntegerNumber(integer_value) => (INTEGER_TAG, integer_value as u64),
        ScriptValue::FloatNumber(float_value) => (FLOAT_TAG, float_value.to_bits()),
        ScriptValue::TextString(text_value) => {
            let item_text = KeyBlock::copy_bytes(text_value.find_bytes())?;
            // Safety: the cell holds the new string's only use.
            return Some(unsafe { ItemValue::take_cell(item_text.into_cell()) });
        }
        ScriptValue::ArrayItems(array_value) => return Some(ItemValue::create_array(array_value)),
        ScriptValue::SharedValue(shared_value) => return Some(ItemValue::create_shared(shared_value)),
        ScriptValue::ClosureItem(closure_value) => return Some(ItemValue::create_closure(closure_value)),
    };
    // Safety: a cell with no block.
    Some(unsafe {
        ItemValue::take_cell(ValueCell {
            cell_payload,
            cell_tag: u64::from(cell_tag),
        })
    })
}

/// The value of [`create_item`] back; `None` past a memory limit.
pub fn take_item(item_value: ItemValue) -> Option<ScriptValue> {
    match item_value.take_array() {
        // Its use goes with it, so that it stays unshared.
        Ok(array_value) => Some(ScriptValue::ArrayItems(array_value)),
        Err(other_item) => read_item(&other_item),
    }
}

/// Puts an array's value in a slot of the interpreter's; `false`, with
/// nothing done, past a memory limit.
pub fn put_item(slot_cell: &mut ScriptValue, item_value: &ItemValue) -> bool {
    let Some(new_value) = read_item(item_value) else {
        return false;
    };
    slot_cell.write_over(new_value);
    true
}

/// An array's value as the interpreter's own; `None` past a memory limit.
pub fn read_item(item_value: &ItemValue) -> Option<ScriptValue> {
    if item_value.is_unset() {
        return Some(ScriptValue::NoValue);
    }
    if let Some(shared_value) = item_value.view_reference() {
        return Some(ScriptValue::SharedValue(shared_value.clone()));
    }
    Some(match item_value.view_value() {
        ValueView::NullValue => ScriptValue::NullValue,
        ValueView::BooleanValue(boolean_value) => ScriptValue::BooleanValue(boolean_value),
        ValueView::IntegerNumber(integer_value) => ScriptValue::IntegerNumber(integer_value),
        ValueView::FloatNumber(float_value) => ScriptValue::FloatNumber(float_value),
        ValueView::TextBytes(text_bytes) => {
            ScriptValue::TextString(TextValue::create_joined(text_bytes, b"")?)
        }
        ValueView::ArrayItems(_) => match item_value.clone().take_array() {
            Ok(array_value) => ScriptValue::ArrayItems(array_value),
            Err(_) => ScriptValue::NullValue,
        },
        ValueView::ClosureItem(closure_view) => ScriptValue::ClosureItem(closure_view.share_closure()),
    })
}

/// The key a string of the interpreter's is.
pub fn create_key_text(text_value: &TextValue) -> Option<KeyText> {
    KeyText::create_text(text_value.find_bytes())
}

/// Whether a key of an array is a string of the interpreter's own.
pub fn is_same_key(key_text: &KeyText, text_value: &TextValue) -> bool {
    key_text.find_bytes() == text_value.find_bytes()
}

/// The string a key of an array is, as the interpreter's own.
pub fn read_key_text(_key_place: usize, key_text: &KeyText) -> Option<TextValue> {
    TextValue::create_joined(key_text.find_bytes(), b"")
}
