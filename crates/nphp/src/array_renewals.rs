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

/// Whether nothing but values and arrays of numbers and strings are in an
/// array, and no reference: a call with two of these can't fail, so what it
/// writes over is not looked at again.
pub fn is_flat_array(array_view: ArrayView<'_>) -> bool {
    !array_view.has_references()
        && array_view
            .read_place_items()
            .iter()
            .filter_map(ItemValue::view_array)
            .all(|inner_view| {
                !inner_view.has_references()
                    // Strings are the first of the values that have a block.
                    && find_most_mark(inner_view.read_place_items()) <= FIRST_BLOCK_MARK
            })
}

/// Writes a use of a value over another one: nothing for a block that is
/// there already.
#[inline(always)]
fn write_item_use(held_item: &mut ItemValue, new_item: &ItemValue) {
    if !held_item.is_block() && !new_item.is_block() {
        // Safety: a value with no block is its bytes.
        unsafe { copy_item_bytes(core::slice::from_ref(new_item), held_item) };
        return;
    }
    // Safety: two values, of which only the bytes are looked at.
    let is_same = held_item.is_block()
        && new_item.is_block()
        && unsafe { read_item_word(held_item) == read_item_word(new_item) };
    if !is_same {
        held_item.write_over(new_item.clone());
    }
}

/// What is written over a value: the list of two others.
#[inline(always)]
fn write_item_pair(
    held_item: &mut ItemValue,
    (first_item, later_item): (&ItemValue, &ItemValue),
) -> Option<()> {
    if let Some(held_array) = held_item.find_array_mut()
        && held_array.is_renewable(LIST_FORM, 2)
        && held_array.find_view().find_header().room_count == 2
    {
        // Safety: a list of the caller's own with two values.
        unsafe {
            let held_pair = &mut *held_array.find_view().find_items().cast::<[ItemValue; 2]>();
            write_item_use(&mut held_pair[0], first_item);
            write_item_use(&mut held_pair[1], later_item);
            held_array.write_list_end(2, find_room_marks(2));
        }
        return Some(());
    }
    let new_list = ArrayValue::create_joined_list(
        (1, NewItems::CopiedItems(core::slice::from_ref(first_item))),
        (1, NewItems::CopiedItems(core::slice::from_ref(later_item))),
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
        if !self.is_renewable(LIST_FORM, item_count) {
            return false;
        }
        // Safety: a list of the caller's own with as many values.
        unsafe {
            let held_items =
                core::slice::from_raw_parts_mut(self.find_view().find_items(), item_count);
            let (held_first, held_later) = held_items.split_at_mut(first_items.len());
            for (held_part, new_items) in [(held_first, first_items), (held_later, later_items)] {
                for (held_item, new_item) in held_part.iter_mut().zip(new_items) {
                    write_item_use(held_item, new_item);
                }
            }
            self.write_list_end(item_count as u32, find_room_marks(item_count as u32));
        }
        true
    }

    /// The array as what `array_merge_recursive` (`merges_values`) or
    /// `array_replace_recursive` makes of two others: `None` when it has
    /// other keys than the first of them, or one of them is no array these
    /// functions join quickly. It may then have some of the new values:
    /// nothing reads it any more. `IS_INNER`: whether it is in another one
    /// they are the arrays of; `join_inner` makes a new one of such two.
    ///
    /// Of [`is_flat_array`]s, as the caller asked.
    #[inline(never)]
    pub fn renew_deeply<const IS_INNER: bool>(
        &mut self,
        (first_view, later_view): (ArrayView<'_>, ArrayView<'_>),
        merges_values: bool,
        join_inner: InnerJoin,
    ) -> Option<()> {
        let first_items = first_view.read_whole_items()?;
        let later_items = later_view.read_whole_items()?;
        let is_copy = !merges_values || IS_INNER;
        if is_copy && first_view.find_pointer_place() != 0 {
            return None;
        }
        let item_count = first_items.len();
        let is_list = first_view.is_list();
        if is_list && merges_values {
            return (later_view.is_list()
                && (!IS_INNER || first_view.ends_as_list())
                && self.renew_joined_list(first_items, later_items))
            .then_some(());
        }
        let block_form = if is_list { LIST_FORM } else { TABLE_FORM };
        if later_items.len() > item_count || !self.is_renewable(block_form, item_count) {
            return None;
        }
        // Safety: an array of the caller's own with as many values.
        let held_items =
            unsafe { core::slice::from_raw_parts_mut(self.find_view().find_items(), item_count) };
        if is_list {
            if !later_view.is_list() {
                return None;
            }
            let (held_joined, held_copied) = held_items.split_at_mut(later_items.len());
            let (first_joined, first_copied) = first_items.split_at(later_items.len());
            for ((held_item, first_item), later_item) in
                held_joined.iter_mut().zip(first_joined).zip(later_items)
            {
                renew_joined_item::<IS_INNER>(
                    held_item,
                    (first_item, later_item),
                    merges_values,
                    join_inner,
                )?;
            }
            for (held_item, first_item) in held_copied.iter_mut().zip(first_copied) {
                write_item_use(held_item, first_item);
            }
        } else {
            if item_count > MOST_RENEWED_ITEMS || !self.has_same_words(first_view) {
                return None;
            }
            let first_keys = first_view.read_packed_keys()?;
            let later_keys = later_view.read_packed_keys()?;
            // The later keys most often come in the order of the first.
            let mut next_place = 0;
            let mut found_count = 0;
            for ((held_item, first_item), first_key) in
                held_items.iter_mut().zip(first_items).zip(first_keys)
            {
                let later_place = if later_keys.get(next_place) == Some(first_key) {
                    next_place
                } else if let Some(later_place) = later_keys
                    .iter()
                    .position(|later_key| later_key == first_key)
                {
                    later_place
                } else {
                    write_item_use(held_item, first_item);
                    continue;
                };
                renew_joined_item::<IS_INNER>(
                    held_item,
                    (first_item, &later_items[later_place]),
                    merges_values,
                    join_inner,
                )?;
                next_place = later_place + 1;
                found_count += 1;
            }
            if found_count != later_keys.len() {
                return None;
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
            if is_list {
                (*array_header).key_marks = first_view.find_header().key_marks;
            }
        }
        Some(())
    }

    /// Whether two tables with as many places have the same words of keys,
    /// and this one no whole numbers.
    #[inline(always)]
    fn has_same_words(&self, other_view: ArrayView<'_>) -> bool {
        let own_view = self.find_view();
        // Safety: each place in use has its key.
        let [own_keys, other_keys] = unsafe {
            [own_view, other_view].map(|array_view| {
                core::slice::from_raw_parts(array_view.find_keys(), array_view.count_places())
            })
        };
        own_view.lacks_number_keys()
            && own_keys
                .iter()
                .zip(other_keys)
                .fold(0, |differing_bits, (own_key, other_key)| {
                    differing_bits | (own_key ^ other_key)
                })
                == 0
    }
}

/// What is written over the value at a key or place that both arrays of
/// [`ArrayValue::renew_deeply`] have.
#[inline(always)]
fn renew_joined_item<const IS_INNER: bool>(
    held_item: &mut ItemValue,
    (first_item, later_item): (&ItemValue, &ItemValue),
    merges_values: bool,
    join_inner: InnerJoin,
) -> Option<()> {
    match (first_item.view_array(), later_item.view_array()) {
        (None, None) if merges_values => write_item_pair(held_item, (first_item, later_item))?,
        (Some(first_inner), Some(later_inner)) if !IS_INNER => {
            let inner_views = (first_inner, later_inner);
            if held_item.find_array_mut().is_none_or(|held_array| {
                held_array
                    .renew_deeply::<true>(inner_views, merges_values, join_inner)
                    .is_none()
            }) {
                // Another one than there was: the next turn has it.
                let joined_array = join_inner(inner_views, merges_values)?;
                held_item.write_over(ItemValue::create_array(joined_array));
            }
        }
        (Some(_), Some(_)) => return None,
        _ if !merges_values => write_item_use(held_item, later_item),
        _ => return None,
    }
    Some(())
}
