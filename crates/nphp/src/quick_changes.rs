//! The calls of PHP's functions that change the array of a variable
//! (epic 21, story 2) that need no conversion, no warning and no message,
//! written once for both modes: a list or a small table of the variable's
//! own, with no element taken out and no reference, that no `foreach` by
//! reference walks. Any other call gives `None`, with nothing done, and
//! `array_builders.rs` does it.

use crate::array_blocks::{ArrayValue, ElementRun};
use crate::array_items::ItemValue;
use crate::value_rules::*;

/// A call with the values after the array in cells of its own, which have
/// none after it. `wants_result`: whether anything looks at what the
/// function gives. That is handed over by `give_item`, in each way of its
/// own: put together in memory from several ways, the processor would wait
/// for it.
#[inline(always)]
pub fn change_quick_array<GivenItem>(
    function_number: i64,
    changed_array: &mut ArrayValue,
    argument_items: &mut [ItemValue],
    wants_result: bool,
    give_item: impl FnOnce(ItemValue) -> GivenItem,
) -> Option<GivenItem> {
    let is_plain = |item_value: &ItemValue| !item_value.is_unset() && !item_value.is_reference();
    let count_changed = |changed_array: &ArrayValue| {
        if wants_result {
            ItemValue::create_integer(changed_array.find_view().count_elements() as i64)
        } else {
            ItemValue::NULL_VALUE
        }
    };
    match function_number {
        PUSH_VALUES_FUNCTION => {
            if !argument_items.iter().all(is_plain)
                || !changed_array.open_list_end(argument_items.len())
            {
                return None;
            }
            for argument_item in argument_items {
                let item_value = core::mem::replace(argument_item, ItemValue::NO_VALUE);
                // There is room for each.
                changed_array.append_quickly(item_value);
            }
            Some(give_item(count_changed(changed_array)))
        }
        POP_VALUE_FUNCTION if argument_items.is_empty() => {
            changed_array.take_last_quickly().map(give_item)
        }
        SHIFT_VALUE_FUNCTION if argument_items.is_empty() => {
            changed_array.take_first_quickly().map(give_item)
        }
        UNSHIFT_VALUES_FUNCTION => {
            if !argument_items.iter().all(is_plain)
                || !changed_array.open_front(argument_items.len())
            {
                return None;
            }
            changed_array.write_front(argument_items);
            Some(give_item(count_changed(changed_array)))
        }
        SPLICE_ARRAY_FUNCTION => {
            splice_quickly(changed_array, argument_items, wants_result).map(give_item)
        }
        _ => None,
    }
}

/// `array_splice` of a list, with a list, or nothing, in the place of what
/// it takes out.
#[inline(always)]
fn splice_quickly(
    changed_array: &mut ArrayValue,
    argument_items: &mut [ItemValue],
    wants_result: bool,
) -> Option<ItemValue> {
    if argument_items.len() > 3 {
        return None;
    }
    let offset = argument_items.first()?.view_integer()?;
    let length = match argument_items.get(1) {
        Some(length_item) => Some(length_item.view_integer()?),
        None => None,
    };
    let new_items = match argument_items.get(2) {
        Some(new_item) => {
            let new_view = new_item.view_array()?;
            if new_view.count_elements() == 0 {
                &[]
            } else {
                new_view.read_whole_items()?
            }
        }
        None => &[],
    };
    let element_count = changed_array.find_view().count_elements();
    let element_run = ElementRun::create_run(element_count, offset, length);
    let removed_item = changed_array.splice_quickly(element_run, new_items, wants_result)?;
    for argument_item in argument_items {
        drop(core::mem::replace(argument_item, ItemValue::NO_VALUE));
    }
    Some(removed_item)
}
