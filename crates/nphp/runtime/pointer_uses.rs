//! What the functions of an array's own pointer (`current`, `next` and the
//! others) give in a compiled program: shared by its runtime and by the
//! piece for calls by name.

use crate::array_blocks::{ArrayKey, ArrayView};
use crate::array_items::ItemValue;
use crate::value_cells::{append_frame_views, write_failure};
use crate::value_rules::{NumberValue, PointerUse};

/// PHP's TypeError for `next` and the others of a value that is no array,
/// with the call's frame: the length of its message.
#[cold]
pub fn refuse_pointer_value(pointer_use: PointerUse, given_item: &ItemValue) -> u64 {
    let given_view = given_item.view_value();
    append_frame_views(
        write_failure(pointer_use.refuse_value(given_view)),
        pointer_use.find_spot().function_name,
        core::iter::once(given_view),
    )
}

/// What `current`, `key` and the others give of an array.
pub fn read_pointed_item(array_view: ArrayView<'_>, pointer_use: PointerUse) -> ItemValue {
    let is_key = pointer_use == PointerUse::ReadKey;
    let Some(item_place) = array_view.find_pointed_place() else {
        return if is_key {
            ItemValue::NULL_VALUE
        } else {
            ItemValue::create_boolean(false)
        };
    };
    if !is_key {
        return array_view
            .find_place_value(item_place)
            .map_or(ItemValue::NULL_VALUE, ItemValue::clone);
    }
    match (
        array_view.find_place_text(item_place),
        array_view.find_place_key(item_place),
    ) {
        // Safety: the cell is the string's own use of its block.
        (Some(key_text), _) => key_text
            // As the compiled code counts places: from 1.
            .read_text(item_place + 1)
            .map_or(ItemValue::NULL_VALUE, |key_block| unsafe {
                ItemValue::take_cell(key_block.into_cell())
            }),
        (None, ArrayKey::WholeNumber(key_number)) => {
            ItemValue::create_number(NumberValue::IntegerNumber(key_number))
        }
        (None, ArrayKey::TextKey(_)) => ItemValue::NULL_VALUE,
    }
}
