//! `array_merge_recursive` and `array_replace_recursive` in the blocks of
//! the array their result takes the place of (epic 21, story 2): a loop that
//! joins the same kind of settings again and again makes an array of the
//! same keys each time, with the same arrays inside. Only what changes is
//! written then, and no block is made or given back.

use super::*;

/// Joins two arrays that are at one key of others.
pub type InnerJoin = fn((ArrayView<'_>, ArrayView<'_>), bool) -> Option<ArrayValue>;

/// The most elements an array written over has here.
const MOST_RENEWED_ITEMS: usize = 16;

/// Whether nothing but values and arrays of values are in an array, and no
/// reference: a call with two of these can't fail, so what it writes over
/// is not looked at again.
pub fn is_flat_array(array_view: ArrayView<'_>) -> bool {
    !array_view.has_references()
        && array_view
            .read_place_items()
            .iter()
            .filter_map(ItemValue::view_array)
            .all(|inner_view| {
                !inner_view.has_references()
                    && !inner_view
                        .read_place_items()
                        .iter()
                        .any(|inner_item| inner_item.view_array().is_some())
            })
}

/// Writes a use of a value over another one: nothing for a block that is
/// there already.
#[inline(always)]
fn write_item_use(held_item: &mut ItemValue, new_item: &ItemValue) {
    // Safety: two values, of which only the bytes are looked at.
    let is_same = held_item.is_block()
        && new_item.is_block()
        && unsafe { read_item_word(held_item) == read_item_word(new_item) };
    if !is_same {
        held_item.write_over(new_item.clone());
    }
}

/// What is written over a value: a list of two runs of values.
#[inline(always)]
fn write_joined_list(
    held_item: &mut ItemValue,
    first_items: &[ItemValue],
    later_items: &[ItemValue],
) -> Option<()> {
    if let Some(held_array) = held_item.find_array_mut()
        && held_array.renew_joined_list(first_items, later_items)
    {
        return Some(());
    }
    let new_list = ArrayValue::create_joined_list(
        (first_items.len(), NewItems::CopiedItems(first_items)),
        (later_items.len(), NewItems::CopiedItems(later_items)),
    )?;
    held_item.write_over(ItemValue::create_array(new_list));
    Some(())
}

impl ArrayValue {
    /// Whether nothing else uses the array, which has this form, a value
    /// in each of so many places, and no reference.
    #[inline(always)]
    fn is_renewable(&self, block_form: u8, item_count: usize) -> bool {
        self.has_quick_form(block_form)
            && self.find_view().find_header().used_count as usize == item_count
    }

    /// The list as one just made of two runs of values: `false`, with
    /// nothing done, when it is none of as many.
    #[inline(always)]
    fn renew_joined_list(&mut self, first_items: &[ItemValue], later_items: &[ItemValue]) -> bool {
        let item_count = first_items.len() + later_items.len();
        if !self.is_renewable(LIST_FORM, item_count)
            || self.find_view().find_header().room_count as usize != item_count
        {
            return false;
        }
        // Safety: a list of the caller's own with as many values.
        unsafe {
            let held_items =
                core::slice::from_raw_parts_mut(self.find_view().find_items(), item_count);
            for (held_item, new_item) in held_items
                .iter_mut()
                .zip(first_items.iter().chain(later_items))
            {
                write_item_use(held_item, new_item);
            }
            self.write_list_end(item_count as u32, find_room_marks(item_count as u32));
        }
        true
    }

    /// The array as what `array_merge_recursive` (`merges_values`) or
    /// `array_replace_recursive` makes of two others: `None` when it has
    /// other keys than the first of them, or one of them is no array these
    /// functions join quickly. It may then have some of the new values:
    /// nothing reads it any more. `is_inner`: whether it is in another one
    /// they are the arrays of; `join_inner` makes a new one of such two.
    ///
    /// Of [`is_flat_array`]s, as the caller asked.
    #[inline(never)]
    pub fn renew_deeply(
        &mut self,
        (first_view, later_view): (ArrayView<'_>, ArrayView<'_>),
        (merges_values, is_inner): (bool, bool),
        join_inner: InnerJoin,
    ) -> Option<()> {
        let first_items = first_view.read_whole_items()?;
        let is_copy = !merges_values || is_inner;
        if is_copy && first_view.find_pointer_place() != 0 {
            return None;
        }
        let later_items = later_view.read_whole_items()?;
        let item_count = first_items.len();
        if first_view.is_list() {
            if !later_view.is_list() {
                return None;
            }
            if merges_values {
                return (!is_inner || first_view.ends_as_list())
                    .then(|| self.renew_joined_list(first_items, later_items))?
                    .then_some(());
            }
            if later_items.len() > item_count || !self.is_renewable(LIST_FORM, item_count) {
                return None;
            }
        } else if later_items.len() > item_count
            || item_count > MOST_RENEWED_ITEMS
            || !self.is_renewable(TABLE_FORM, item_count)
        {
            return None;
        }
        // The place of the later value for each of the first: one more
        // than it, and 0 for none.
        let mut later_places = [0u8; MOST_RENEWED_ITEMS];
        let is_table = !first_view.is_list();
        if is_table {
            let first_keys = first_view.read_packed_keys()?;
            let later_keys = later_view.read_packed_keys()?;
            if self.find_view().read_packed_keys()? != first_keys {
                return None;
            }
            for (later_place, later_key) in later_keys.iter().enumerate() {
                let own_place = first_keys
                    .iter()
                    .position(|first_key| first_key == later_key)?;
                later_places[own_place] = later_place as u8 + 1;
            }
        }
        // Safety: an array of the caller's own with as many values.
        let held_items =
            unsafe { core::slice::from_raw_parts_mut(self.find_view().find_items(), item_count) };
        for (place_index, (held_item, first_item)) in
            held_items.iter_mut().zip(first_items).enumerate()
        {
            let later_place = if is_table {
                usize::from(later_places[place_index % MOST_RENEWED_ITEMS]).wrapping_sub(1)
            } else {
                place_index
            };
            let Some(later_item) = later_items.get(later_place) else {
                write_item_use(held_item, first_item);
                continue;
            };
            match (first_item.view_array(), later_item.view_array()) {
                (Some(first_inner), Some(later_inner)) if !is_inner => {
                    if held_item.find_array_mut().is_none_or(|held_array| {
                        held_array
                            .renew_deeply(
                                (first_inner, later_inner),
                                (merges_values, true),
                                join_inner,
                            )
                            .is_none()
                    }) {
                        // Another one than there was: the next turn has it.
                        let joined_array = join_inner((first_inner, later_inner), merges_values)?;
                        held_item.write_over(ItemValue::create_array(joined_array));
                    }
                }
                (Some(_), Some(_)) => return None,
                _ if !merges_values => write_item_use(held_item, later_item),
                (None, None) => write_joined_list(
                    held_item,
                    core::slice::from_ref(first_item),
                    core::slice::from_ref(later_item),
                )?,
                _ => return None,
            }
        }
        // Safety: the header of the caller's own array.
        unsafe {
            let array_header = self.header_address.as_ptr();
            (*array_header).pointer_place = 0;
            (*array_header).next_key = if is_copy {
                first_view.find_next_key()
            } else {
                NO_NEXT_KEY
            };
            if !is_table {
                (*array_header).key_marks = first_view.find_header().key_marks;
            }
        }
        Some(())
    }
}
