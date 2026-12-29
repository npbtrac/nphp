//! What PHP's functions that build or change an array do to its places
//! (epic 21, story 2): elements added from another array under PHP's rules
//! for the keys, taken out at an end, and put in at the front or in the
//! middle. An array that is changed ends in the form PHP's has, a list or
//! a table, as what comes after can tell which it is.

use super::*;
use crate::item_scans::move_item_bytes;
use crate::walk_records::NO_PLACE;

/// The elements [`ArrayValue::replace_run`] takes out, after PHP's rules
/// for `offset` and `length`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ElementRun {
    /// How many elements are before it.
    pub first_element: usize,
    pub element_count: usize,
}

impl ElementRun {
    /// Of an array of `whole_count` elements. An `offset` below 0 counts
    /// from the end, and so does where a `length` below 0 stops; with no
    /// length it goes on to the end.
    #[inline(always)]
    pub fn create_run(whole_count: usize, offset: i64, length: Option<i64>) -> ElementRun {
        let whole_count = whole_count as i64;
        let first_element = if offset > whole_count {
            whole_count
        } else if offset < 0 {
            whole_count.saturating_add(offset).max(0)
        } else {
            offset
        };
        let left_count = whole_count - first_element;
        let element_count = match length {
            None => left_count,
            Some(length) if length < 0 => left_count.saturating_add(length).max(0),
            Some(length) => length.min(left_count),
        };
        ElementRun {
            first_element: first_element as usize,
            element_count: element_count as usize,
        }
    }
}

/// Where an element is once `new_count` values are in the place of a run;
/// [`NO_PLACE`] for one of the run.
fn find_kept_place(element_run: ElementRun, new_count: usize, element_index: usize) -> usize {
    let ElementRun {
        first_element,
        element_count: run_count,
    } = element_run;
    if element_index < first_element {
        element_index
    } else if element_index < first_element + run_count {
        NO_PLACE
    } else {
        element_index - run_count + new_count
    }
}

impl<'array> ArrayView<'array> {
    /// The place of the element with this many before it.
    #[inline(always)]
    pub fn find_element_place(self, element_index: usize) -> Option<usize> {
        if self.count_places() == self.count_elements() {
            return (element_index < self.count_places()).then_some(element_index);
        }
        (0..self.count_places())
            .filter(|&place_index| self.find_place_value(place_index).is_some())
            .nth(element_index)
    }

    /// The places that have an element, from a place on.
    #[inline(always)]
    pub fn walk_places(self, first_place: usize) -> impl Iterator<Item = usize> {
        (first_place..self.count_places())
            .filter(move |&place_index| self.find_place_value(place_index).is_some())
    }

    /// Where a place goes when those of elements taken out are closed up;
    /// one past the last place stays.
    fn find_closed_place(self, place_index: usize) -> usize {
        if place_index < self.count_places() {
            self.count_elements_before(place_index)
        } else {
            place_index
        }
    }

    /// Whether a place is that of an element taken out.
    fn is_emptied_place(self, place_index: usize) -> bool {
        place_index < self.count_places() && self.find_place_value(place_index).is_none()
    }

    /// Where a loop by reference goes on after `array_splice` puts
    /// `new_count` values in the place of `element_run`, when the next
    /// place it was to look at is `walked_place`. The array is as before.
    ///
    /// PHP moves the loop once for each element it copies, so one is moved
    /// again when it meets an element after it: it leaves elements out when
    /// the array grows. And it counts the elements taken out twice when the
    /// call's result is used (`php_splice` in PHP's `ext/standard/array.c`).
    #[cold]
    #[inline(never)]
    fn find_spliced_place(
        self,
        element_run: ElementRun,
        (new_count, wants_removed): (usize, bool),
        mut walked_place: usize,
    ) -> usize {
        let ElementRun {
            first_element,
            element_count: run_count,
        } = element_run;
        let end_element = first_element + run_count;
        let has_later = self.count_elements() > end_element;
        let mut new_place = first_element + new_count;
        if wants_removed {
            new_place += run_count;
        }
        // One past the last element that stays before the run.
        let mut kept_end = 0;
        let mut is_taken = false;
        for (element_index, place_index) in self.walk_places(0).enumerate() {
            if element_index < first_element {
                if walked_place == place_index {
                    return element_index;
                }
                kept_end = place_index + 1;
            } else if element_index < end_element {
                is_taken |= walked_place == place_index && self.is_list();
            } else {
                if core::mem::take(&mut is_taken) {
                    walked_place = end_element;
                }
                if walked_place == place_index {
                    walked_place = new_place;
                }
                new_place += 1;
            }
        }
        if is_taken {
            walked_place = end_element;
        }
        // PHP's array ends at the last element left then, and so does a loop
        // past it, but for one whose element was the only one taken out.
        let is_cut = !has_later && run_count > 0 && !(is_taken && run_count == 1);
        if is_cut {
            walked_place.min(kept_end)
        } else {
            walked_place
        }
    }

    /// Whether PHP gives the array itself for `array_merge($array, [])`: a
    /// list with every element in its place, or a table with strings for
    /// keys alone.
    pub fn merges_whole(self) -> bool {
        if self.is_list() {
            return self.is_filled_whole();
        }
        self.walk_places(0)
            .all(|place_index| self.find_place_text(place_index).is_some())
    }

    /// Whether its first element has a string as its key: PHP makes a table
    /// of what it copies to at once then, and else starts with a list.
    pub fn starts_with_text(self) -> bool {
        !self.is_list()
            && self
                .walk_places(0)
                .next()
                .is_some_and(|place_index| self.find_place_text(place_index).is_some())
    }
}

impl ArrayValue {
    /// An array to add `room_count` elements to, `is_table` when PHP's is
    /// one from the start.
    pub fn create_growing(is_table: bool, room_count: usize) -> Result<ArrayValue, ArrayFailure> {
        if room_count == 0 {
            return Ok(ArrayValue::create_empty());
        }
        let first_room = if is_table {
            room_count.max(FIRST_ROOM as usize)
        } else {
            room_count
        };
        ArrayValue::create_given(is_table, first_room).ok_or(ArrayFailure::MemoryShortage)
    }

    /// Puts an element at a key, in the place of the one there: a
    /// reference is replaced, not written through, and one that is given
    /// stays one.
    #[cfg_attr(nphp_borrows_lists, inline(never))]
    pub fn write_key_item(
        &mut self,
        array_key: ArrayKey<'_>,
        key_text: Option<&KeyText>,
        item_value: ItemValue,
    ) -> Result<(), ArrayFailure> {
        match self.find_own_place(array_key)? {
            Some(own_place) => self.write_element(own_place, item_value),
            None if item_value.is_reference() => {
                let own_place =
                    self.insert_item(array_key, key_text.cloned(), ItemValue::NULL_VALUE)?;
                self.write_element(own_place, item_value);
            }
            None => {
                self.insert_item(array_key, key_text.cloned(), item_value)?;
            }
        }
        Ok(())
    }

    /// Takes the value at a place of an array of the caller's own, which
    /// has `null` and no reference then, for the caller to write over; and
    /// whether it was a reference's.
    pub fn take_element(&mut self, place_index: usize) -> (ItemValue, bool) {
        let shared_item = self
            .find_view()
            .find_place_element(place_index)
            .filter(|item_value| item_value.is_reference())
            .map(|item_value| item_value.see_through().clone());
        if let Some(held_item) = shared_item {
            self.write_element(place_index, ItemValue::NULL_VALUE);
            return (held_item, true);
        }
        let own_item = self.find_place_mut(place_index);
        (core::mem::replace(own_item, ItemValue::NULL_VALUE), false)
    }

    /// `$array[] = <item>`, where a reference stays one.
    pub fn append_element(&mut self, item_value: ItemValue) -> Result<(), ArrayFailure> {
        if !item_value.is_reference() {
            return self.append_item(item_value);
        }
        let own_place = self.append_slowly(ItemValue::NULL_VALUE)?;
        self.write_element(own_place, item_value);
        Ok(())
    }

    /// Adds `item_value` as the element another array has at a place: at
    /// its key when that is a string, or when `keeps_numbers`, over the
    /// element there; else after the last one.
    #[cfg_attr(nphp_borrows_lists, inline(never))]
    pub fn add_place(
        &mut self,
        (other_view, place_index): (ArrayView<'_>, usize),
        keeps_numbers: bool,
        item_value: ItemValue,
    ) -> Result<(), ArrayFailure> {
        match other_view.find_place_key(place_index) {
            ArrayKey::WholeNumber(_) if !keeps_numbers => self.append_element(item_value),
            array_key => {
                let key_text = other_view.find_place_text(place_index);
                self.write_key_item(array_key, key_text, item_value)
            }
        }
    }

    /// Copies the elements at `place_items`, places of another array, as
    /// [`Self::add_place`] does.
    pub fn add_places(
        &mut self,
        other_view: ArrayView<'_>,
        mut place_items: impl Iterator<Item = usize>,
        keeps_numbers: bool,
    ) -> Result<(), ArrayFailure> {
        place_items.try_for_each(|place_index| {
            let item_value = &other_view.read_place_items()[place_index];
            self.add_place(
                (other_view, place_index),
                keeps_numbers,
                item_value.copy_item(),
            )
        })
    }

    /// The array the keys of `array_fill` make: `item_count` elements, one
    /// at least, from `first_key` on, each a copy of the value.
    pub fn create_repeated(
        first_key: i64,
        item_count: usize,
        item_value: ItemValue,
    ) -> Result<ArrayValue, ArrayFailure> {
        if first_key < 0 || first_key >= item_count as i64 {
            let mut new_table = ArrayValue::create_growing(true, item_count)?;
            for item_index in 0..item_count {
                let array_key = ArrayKey::WholeNumber(first_key + item_index as i64);
                new_table.insert_item(array_key, None, item_value.clone())?;
            }
            return Ok(new_table);
        }
        let first_place = first_key as usize;
        let new_list = ArrayValue::create_list(first_place + item_count, |place_index| {
            if place_index < first_place {
                ItemValue::NO_VALUE
            } else {
                item_value.clone()
            }
        })
        .ok_or(ArrayFailure::MemoryShortage)?;
        // Safety: the header of a list of ours.
        unsafe { (*new_list.header_address.as_ptr()).element_count = item_count as u32 };
        Ok(new_list)
    }

    /// `array_pop`: takes the last element out, and puts the array's own
    /// pointer at its first.
    pub fn take_last(&mut self) -> Result<Option<ItemValue>, ArrayFailure> {
        let array_view = self.find_view();
        let last_place = (0..array_view.count_places())
            .rev()
            .find(|&place_index| array_view.find_place_value(place_index).is_some());
        let Some(last_place) = last_place else {
            self.renew_old_empty()?;
            return Ok(None);
        };
        self.make_own()?;
        let array_view = self.find_view();
        let lowers_key = matches!(
            array_view.find_place_key(last_place),
            ArrayKey::WholeNumber(key_number)
                if key_number == array_view.find_next_key().wrapping_sub(1)
        );
        let last_item = self.remove_place(last_place);
        // Safety: the header of an array of the caller's own.
        unsafe { (*self.header_address.as_ptr()).next_key -= i64::from(lowers_key) };
        self.point_to_first();
        Ok(Some(settle_taken(last_item)))
    }

    /// Puts the array's own pointer at its first element, in an array of
    /// the caller's own.
    fn point_to_first(&mut self) {
        let array_view = self.find_view();
        let first_place = array_view
            .find_next_place(0)
            .unwrap_or(array_view.count_places());
        self.set_pointer_place(first_place);
    }

    /// `array_shift`: takes the first element out. The whole numbers among
    /// the other keys are 0, 1, 2 and so on after it.
    pub fn take_first(&mut self) -> Result<Option<ItemValue>, ArrayFailure> {
        let Some(first_place) = self.find_view().find_next_place(0) else {
            self.renew_old_empty()?;
            return Ok(None);
        };
        self.make_own()?;
        let array_view = self.find_view();
        if !array_view.is_list() {
            let first_item = self.remove_place(first_place);
            self.renumber_table();
            return Ok(Some(settle_taken(first_item)));
        }
        let old_count = array_view.count_places();
        self.keep_php_room();
        // Safety: a list of the caller's own, whose elements are moved each
        // once, to places before their own.
        let first_item = unsafe {
            let array_header = self.header_address.as_ptr();
            let item_start = self.find_view().find_items();
            let first_item = item_start.add(first_place).replace(ItemValue::NO_VALUE);
            // PHP moves no loop that is at the place of an element taken out
            // before.
            self.move_walked_places(|walked_place| {
                if walked_place != first_place && array_view.is_emptied_place(walked_place) {
                    walked_place
                } else {
                    array_view.find_closed_place(walked_place)
                }
            });
            let new_count = (*array_header).element_count - 1;
            if new_count as usize == old_count - 1 {
                move_item_bytes(item_start.add(1), item_start, old_count - 1);
            } else {
                let mut new_place = 0;
                for place_index in 0..old_count {
                    if !(*item_start.add(place_index)).is_unset() {
                        core::ptr::copy(item_start.add(place_index), item_start.add(new_place), 1);
                        new_place += 1;
                    }
                }
            }
            (*array_header).element_count = new_count;
            (*array_header).used_count = new_count;
            (*array_header).next_key = i64::from(new_count);
            (*array_header).pointer_place = 0;
            if new_count == 0 {
                self.write_shared_form(false);
            }
            first_item
        };
        Ok(Some(settle_taken(first_item)))
    }

    /// The end of [`Self::replace_run`] in a list with every element in its
    /// place, of the caller's own and with room for `new_count` values in
    /// the place of those of the run.
    fn replace_list_run(
        &mut self,
        element_run: ElementRun,
        (new_count, mut new_items): (usize, impl Iterator<Item = ItemValue>),
        removed_list: Option<ArrayValue>,
    ) -> Option<ArrayValue> {
        let ElementRun {
            first_element,
            element_count: run_count,
        } = element_run;
        let array_view = self.find_view();
        let has_references = array_view.has_references();
        if self.is_walked() {
            move_walk_records(
                (array_view.find_address(), array_view.find_address(), false),
                &|walked_place, is_last| {
                    if is_last {
                        return find_kept_place(element_run, new_count, walked_place);
                    }
                    array_view.find_spliced_place(
                        element_run,
                        (new_count, removed_list.is_some()),
                        walked_place,
                    )
                },
            );
        }
        // Safety: the elements of the run, each taken once.
        unsafe {
            let run_start = array_view.find_items().add(first_element);
            for run_index in 0..run_count {
                let taken_item = run_start.add(run_index).replace(ItemValue::NO_VALUE);
                match &removed_list {
                    Some(removed_list) => {
                        removed_list
                            .find_view()
                            .find_items()
                            .add(run_index)
                            .write(taken_item);
                    }
                    None => drop(taken_item),
                }
            }
        }
        self.move_later_items(first_element, run_count, new_count);
        let mut has_reference = has_references;
        // Safety: the places the list just got.
        unsafe {
            let run_start = self.find_view().find_items().add(first_element);
            for value_index in 0..new_count {
                let new_item = new_items.next().unwrap_or(ItemValue::NULL_VALUE);
                has_reference |= new_item.is_reference();
                run_start.add(value_index).write(new_item);
            }
        }
        if has_reference {
            self.note_references();
        }
        removed_list.map(|mut removed_list| {
            if has_references {
                removed_list.note_references();
            }
            removed_list
        })
    }

    /// Before a list of the caller's own is made shorter where it is: the
    /// room PHP has for it stays.
    pub(super) fn keep_php_room(&self) {
        let old_count = self.find_view().find_header().used_count;
        if u64::from(old_count) > FIRST_PHP_ROOM {
            let kept_exponent = old_count.next_power_of_two().trailing_zeros() as u8;
            // Safety: the header of an array of the caller's own.
            unsafe {
                let array_header = self.header_address.as_ptr();
                (*array_header).key_marks = (*array_header)
                    .key_marks
                    .max(kept_exponent << KEPT_ROOM_SHIFT);
            }
        }
    }

    /// Gives the whole-number keys of a table of the caller's own the
    /// numbers 0, 1, 2 and so on, in their order.
    fn renumber_table(&mut self) {
        let array_view = self.find_view();
        // Safety: a table of the caller's own; each element moves once, to
        // a place before its own or its own.
        unsafe {
            let array_header = self.header_address.as_ptr();
            let (mut next_number, mut is_changed) = (0, false);
            for place_index in array_view.walk_places(0) {
                if let ArrayKey::WholeNumber(key_number) = array_view.find_place_key(place_index) {
                    is_changed |= key_number != next_number;
                    next_number += 1;
                }
            }
            (*array_header).next_key = next_number;
            if !is_changed {
                self.point_to_first();
                return;
            }
            self.move_walked_places(|walked_place| array_view.find_closed_place(walked_place));
            let hash_seed = array_view.find_seed();
            let (item_start, key_start, hash_start) = (
                array_view.find_items(),
                array_view.find_keys(),
                array_view.find_hashes(),
            );
            let (mut new_place, mut next_number) = (0, 0);
            for place_index in 0..array_view.count_places() {
                if (*item_start.add(place_index)).is_unset() {
                    continue;
                }
                let is_text = *hash_start.add(place_index) & TEXT_KEY_FLAG != 0;
                if place_index != new_place {
                    core::ptr::copy(item_start.add(place_index), item_start.add(new_place), 1);
                    item_start.add(place_index).write(ItemValue::NO_VALUE);
                    *key_start.add(new_place) = *key_start.add(place_index);
                    *hash_start.add(new_place) = *hash_start.add(place_index);
                }
                if !is_text {
                    let array_key = ArrayKey::WholeNumber(next_number);
                    *key_start.add(new_place) = next_number as u64;
                    *hash_start.add(new_place) = hash_array_key(hash_seed, array_key);
                    next_number += 1;
                }
                new_place += 1;
            }
            (*array_header).used_count = new_place as u32;
            (*array_header).pointer_place = 0;
            self.clear_index();
            self.fill_index(new_place);
        }
    }

    /// `array_unshift`: puts `new_count` values before the first element.
    pub fn add_front(
        &mut self,
        new_count: usize,
        mut give_value: impl FnMut(usize) -> Option<ItemValue>,
    ) -> Result<(), ArrayFailure> {
        let array_view = self.find_view();
        let whole_count = new_count + array_view.count_elements();
        let is_table = new_count == 0 && array_view.starts_with_text();
        if whole_count > 0 && array_view.is_list() && array_view.is_filled_whole() {
            self.make_list_room(whole_count)?;
            self.move_walked_places(|walked_place| walked_place + new_count);
            self.move_later_items(0, 0, new_count);
            // Safety: the places the list just got, which hold nothing.
            let mut has_values = true;
            unsafe {
                let item_start = self.find_view().find_items();
                for value_index in 0..new_count {
                    let new_item = give_value(value_index);
                    has_values &= new_item.is_some();
                    item_start
                        .add(value_index)
                        .write(new_item.unwrap_or(ItemValue::NULL_VALUE));
                }
            }
            return if has_values {
                Ok(())
            } else {
                Err(ArrayFailure::MemoryShortage)
            };
        }
        let is_shared = !self.is_unshared();
        let mut new_array = ArrayValue::create_growing(is_table, whole_count)?;
        for value_index in 0..new_count {
            new_array.append_item(give_value(value_index).ok_or(ArrayFailure::MemoryShortage)?)?;
        }
        new_array.add_kept_places(array_view, 0..array_view.count_places(), is_shared)?;
        *self = self.move_loops_to(new_array, &|walked_place, _is_last| {
            walked_place + new_count
        });
        Ok(())
    }

    /// Tells the walks over this array of the caller's own that its places
    /// moved.
    fn move_walked_places(&self, find_new_place: impl Fn(usize) -> usize) {
        let array_view = self.find_view();
        move_walks(array_view, (array_view, false), find_new_place);
    }

    /// The array made of this one's elements that is to take its place, for
    /// the variable that has it, once the loops know of it:
    /// `find_new_place` gives a place of the new one for one of the old, as
    /// that of [`move_walk_records`].
    fn move_loops_to(
        &self,
        mut new_array: ArrayValue,
        find_new_place: &dyn Fn(usize, bool) -> usize,
    ) -> ArrayValue {
        if self.is_walked() {
            if !new_array.is_unshared()
                && let Some(own_empty) = ArrayValue::create_first_room(false)
            {
                // The one empty array of all can't be told of a walk.
                new_array = own_empty;
            }
            if new_array.is_unshared() {
                new_array.mark_walked(true);
                move_walk_records(
                    (
                        self.find_view().find_address(),
                        new_array.find_view().find_address(),
                        !self.is_unshared(),
                    ),
                    find_new_place,
                );
            }
        }
        new_array
    }

    /// Adds the elements at places of the array this one is made of, for
    /// the variable that has it, each as it is: a reference nothing else
    /// uses stays one, unless something else has that array too
    /// (`is_shared`), of which PHP makes a copy first.
    fn add_kept_places(
        &mut self,
        other_view: ArrayView<'_>,
        place_range: core::ops::Range<usize>,
        is_shared: bool,
    ) -> Result<(), ArrayFailure> {
        for place_index in place_range {
            if let Some(item_value) = other_view.find_place_element(place_index) {
                let item_value = if is_shared {
                    item_value.copy_item()
                } else {
                    item_value.clone()
                };
                self.add_place((other_view, place_index), false, item_value)?;
            }
        }
        Ok(())
    }

    /// Makes a list one of the caller's own with room for `whole_count`
    /// values: twice the room when it has to grow, as PHP.
    fn make_list_room(&mut self, whole_count: usize) -> Result<(), ArrayFailure> {
        let array_header = self.find_view().find_header();
        if self.is_unshared() && whole_count <= array_header.room_count as usize {
            return Ok(());
        }
        let wanted_room = if whole_count > array_header.used_count as usize {
            whole_count.next_power_of_two().max(FIRST_ROOM as usize)
        } else {
            array_header.used_count as usize
        };
        self.reserve_list(wanted_room)
    }

    /// Moves the elements after a run of `old_count` places of a list with
    /// every element in its place, of the caller's own, so that the run is
    /// of `new_count` places. Those hold nothing (so must have the old
    /// ones), and are to be written before anything else is done with the
    /// list, which has room for them.
    fn move_later_items(&mut self, first_place: usize, old_count: usize, new_count: usize) {
        let used_count = self.find_view().count_places();
        let whole_count = used_count - old_count + new_count;
        debug_assert!(self.find_view().find_header().room_count as usize >= whole_count);
        // Safety: a list of the caller's own with room for as many places,
        // whose elements after the run move once.
        unsafe {
            let array_header = self.header_address.as_ptr();
            let run_start = self.find_view().find_items().add(first_place);
            move_item_bytes(
                run_start.add(old_count),
                run_start.add(new_count),
                used_count - first_place - old_count,
            );
            (*array_header).used_count = whole_count as u32;
            (*array_header).element_count = whole_count as u32;
            (*array_header).next_key = whole_count as i64;
            (*array_header).pointer_place = 0;
            (*array_header).key_marks = find_room_marks(whole_count as u32);
        }
    }

    /// `array_splice`: puts the values of `new_items`, `new_count` of them,
    /// in the place of a run of elements. The elements taken out, in an
    /// array of their own, when the caller wants them.
    pub fn replace_run(
        &mut self,
        element_run: ElementRun,
        (new_count, new_items): (usize, impl Iterator<Item = ItemValue>),
        wants_removed: bool,
    ) -> Result<Option<ArrayValue>, ArrayFailure> {
        let ElementRun {
            first_element,
            element_count: run_count,
        } = element_run;
        let array_view = self.find_view();
        let place_count = array_view.count_places();
        let is_list = array_view.is_list();
        let whole_count = array_view.count_elements() - run_count + new_count;
        if is_list && array_view.is_filled_whole() && whole_count > 0 {
            self.make_list_room(whole_count)?;
            let removed_list = if wants_removed {
                ArrayValue::create_list(run_count, |_| ItemValue::NO_VALUE)
                    .ok_or(ArrayFailure::MemoryShortage)
                    .map(Some)?
            } else {
                None
            };
            return Ok(self.replace_list_run(element_run, (new_count, new_items), removed_list));
        }
        let is_shared = !self.is_unshared();
        let end_element = first_element + run_count;
        let find_first = |element_index| {
            array_view
                .find_element_place(element_index)
                .unwrap_or(place_count)
        };
        let (first_place, end_place) = (find_first(first_element), find_first(end_element));
        // As PHP, whose new array is a table at once when the first element
        // it gets has a string as its key.
        let has_text = |place_index: usize| {
            place_index < place_count && array_view.find_place_text(place_index).is_some()
        };
        let is_table = if first_element > 0 {
            has_text(find_first(0))
        } else {
            new_count == 0 && has_text(end_place)
        };
        let mut new_array = ArrayValue::create_growing(is_table, whole_count)?;
        new_array.add_kept_places(array_view, 0..first_place, is_shared)?;
        for new_item in new_items.take(new_count) {
            new_array.append_element(new_item)?;
        }
        new_array.add_kept_places(array_view, end_place..place_count, is_shared)?;
        let removed_array = if wants_removed {
            let is_table = run_count > 0 && has_text(first_place);
            let mut removed_array = ArrayValue::create_growing(is_table, run_count)?;
            removed_array.add_kept_places(array_view, first_place..end_place, is_shared)?;
            Some(removed_array)
        } else {
            None
        };
        *self = self.move_loops_to(new_array, &|walked_place, is_last| {
            if is_last {
                let last_element = array_view.count_elements_before(walked_place);
                return find_kept_place(element_run, new_count, last_element);
            }
            array_view.find_spliced_place(element_run, (new_count, wants_removed), walked_place)
        });
        Ok(removed_array)
    }
}

/// The quick ways of the functions that change an array, which do as the
/// others here: `false` or `None`, with nothing done, for any array but
/// those of [`ArrayValue::is_quick_list`] and
/// [`ArrayValue::is_quick_table`].
impl ArrayValue {
    /// Whether it is a list of the caller's own as `[1, 2]` makes one,
    /// which no `foreach` by reference walks.
    #[inline(always)]
    pub(super) fn is_quick_list(&self) -> bool {
        self.has_quick_form(LIST_FORM) && {
            let array_header = self.find_view().find_header();
            array_header.next_key & NEXT_KEY_BITS == i64::from(array_header.used_count)
        }
    }

    /// Whether it is a table of the caller's own, with no element taken out
    /// and no reference, and few enough places to number them anew.
    #[inline(always)]
    fn is_quick_table(&self) -> bool {
        (self.has_quick_form(TABLE_FORM) || self.has_quick_form(WRITTEN_FORM))
            && self.find_view().find_header().room_count <= SMALL_COPY_ROOM
    }

    #[inline(always)]
    pub(super) fn has_quick_form(&self, block_form: u8) -> bool {
        let array_header = self.find_view().find_header();
        array_header.use_count == 1
            && array_header.block_form == block_form
            && array_header.collector_marks & WALKED_MARK == 0
            && array_header.element_count == array_header.used_count
    }

    /// Room for values more after the last one of a list.
    #[inline(always)]
    pub fn open_list_end(&mut self, added_count: usize) -> bool {
        if !self.is_quick_list() {
            return false;
        }
        let array_header = self.find_view().find_header();
        let whole_count = array_header.used_count as usize + added_count;
        whole_count <= array_header.room_count as usize || self.make_list_room(whole_count).is_ok()
    }

    /// The header of a list after its end, or its start, moved: as many
    /// elements as places, and PHP's room for them.
    ///
    /// # Safety
    /// A list of the caller's own with a value in each of these places.
    #[inline(always)]
    pub(super) unsafe fn write_list_end(&mut self, new_count: u32, key_marks: u8) {
        // Safety: the caller's promise.
        unsafe {
            let array_header = self.header_address.as_ptr();
            (*array_header).element_count = new_count;
            (*array_header).used_count = new_count;
            (*array_header).next_key = i64::from(new_count);
            (*array_header).pointer_place = 0;
            (*array_header).key_marks = key_marks;
        }
    }

    /// The marks that keep the room PHP has for a list of `old_count`
    /// ([`Self::keep_php_room`]).
    #[inline(always)]
    fn find_kept_marks(&self, old_count: u32) -> u8 {
        self.find_view()
            .find_header()
            .key_marks
            .max(find_room_marks(old_count))
    }

    /// [`Self::take_last`] of a list.
    #[inline(always)]
    pub fn take_last_quickly(&mut self) -> Option<ItemValue> {
        let old_count = self.find_view().find_header().used_count;
        if old_count == 0 || !self.is_quick_list() {
            return None;
        }
        // Safety: a list of the caller's own, whose last value is taken.
        unsafe {
            let last_place = self.find_view().find_items().add(old_count as usize - 1);
            let last_item = last_place.replace(ItemValue::NO_VALUE);
            self.write_list_end(old_count - 1, self.find_kept_marks(old_count));
            Some(last_item)
        }
    }

    /// [`Self::take_last_quickly`] of a whole number, as it is.
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub fn take_last_number(&mut self) -> Option<i64> {
        let old_count = self.find_view().find_header().used_count;
        if old_count == 0 || !self.is_quick_list() {
            return None;
        }
        // Safety: a list of the caller's own, whose last value needs
        // nothing let go of.
        unsafe {
            let last_place = self.find_view().find_items().add(old_count as usize - 1);
            let last_number = (*last_place).read_whole()?;
            ItemValue::NO_VALUE.write_new(last_place);
            self.write_list_end(old_count - 1, self.find_kept_marks(old_count));
            Some(last_number)
        }
    }

    /// Adds values, none of them unset or a reference, to the end of a list
    /// that has room for them, and gives how many elements it has then;
    /// `None`, with nothing done, for any other. A whole number is copied
    /// and stays where it was too; any other value is moved.
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub fn push_quickly(&mut self, added_items: &mut [ItemValue]) -> Option<u32> {
        let added_count = added_items.len() as u32;
        let old_count = self.find_view().find_header().used_count;
        if !self.is_quick_list()
            || added_count > self.find_view().find_header().room_count - old_count
        {
            return None;
        }
        // Safety: a list of the caller's own with room for each value after
        // its last one, and no value counts before each is there.
        unsafe {
            let end_place = self.find_view().find_items().add(old_count as usize);
            for added_item in &*added_items {
                if added_item.read_whole().is_none()
                    && (added_item.is_unset() || added_item.is_reference())
                {
                    return None;
                }
            }
            for (item_index, added_item) in added_items.iter_mut().enumerate() {
                match added_item.read_whole() {
                    Some(added_number) => ItemValue::create_integer(added_number),
                    None => core::mem::replace(added_item, ItemValue::NO_VALUE),
                }
                .write_new(end_place.add(item_index));
            }
            let new_count = old_count + added_count;
            let array_header = self.header_address.as_ptr();
            (*array_header).element_count = new_count;
            (*array_header).used_count = new_count;
            (*array_header).next_key = i64::from(new_count);
            Some(new_count)
        }
    }

    /// [`Self::take_first`] of a list or a small table.
    #[inline(always)]
    pub fn take_first_quickly(&mut self) -> Option<ItemValue> {
        let old_count = self.find_view().find_header().used_count;
        if old_count == 0 {
            return None;
        }
        if !self.is_quick_list() {
            return self.take_table_first();
        }
        // Safety: a list of the caller's own, whose first value is taken
        // and whose others move once.
        unsafe {
            let item_start = self.find_view().find_items();
            let first_item = ItemValue::take_from(item_start);
            move_item_bytes(item_start.add(1), item_start, old_count as usize - 1);
            self.write_list_end(old_count - 1, self.find_kept_marks(old_count));
            Some(first_item)
        }
    }

    #[inline(never)]
    fn take_table_first(&mut self) -> Option<ItemValue> {
        if !self.is_quick_table() {
            return None;
        }
        let array_view = self.find_view();
        // For the hashes.
        array_view.find_index();
        // Safety: a table of the caller's own, whose first element and key
        // are taken and whose others move once.
        unsafe {
            let first_item = ItemValue::take_from(array_view.find_items());
            release_key(array_view, 0);
            self.move_table_places(1, 0);
            Some(first_item)
        }
    }

    /// Moves the places of a small table from `old_first` on so that they
    /// start at `new_first`, and numbers the keys that are whole numbers
    /// from there on. What is in the places before it is the caller's to
    /// write first, keys and hashes too, or to have taken.
    ///
    /// # Safety
    /// A table of the caller's own with an element in each place, its index
    /// made, and room for as many places.
    #[inline(always)]
    unsafe fn move_table_places(&mut self, old_first: usize, new_first: usize) {
        let array_view = self.find_view();
        let moved_count = array_view.count_places() - old_first;
        let new_count = new_first + moved_count;
        let (item_start, key_start, hash_start) = (
            array_view.find_items(),
            array_view.find_keys(),
            array_view.find_hashes(),
        );
        // Safety: the caller's promise.
        unsafe {
            move_item_bytes(
                item_start.add(old_first),
                item_start.add(new_first),
                moved_count,
            );
            let mut move_key = |moved_index: usize| {
                *key_start.add(new_first + moved_index) = *key_start.add(old_first + moved_index);
                *hash_start.add(new_first + moved_index) = *hash_start.add(old_first + moved_index);
            };
            if new_first < old_first {
                (0..moved_count).for_each(&mut move_key);
            } else {
                (0..moved_count).rev().for_each(&mut move_key);
            }
            let hash_seed = array_view.find_seed();
            let mut next_number = 0;
            for place_index in 0..new_count {
                if place_index < new_first || !is_text_hash(*hash_start.add(place_index)) {
                    *key_start.add(place_index) = next_number;
                    *hash_start.add(place_index) =
                        hash_array_key(hash_seed, ArrayKey::WholeNumber(next_number as i64));
                    next_number += 1;
                }
            }
            let array_header = self.header_address.as_ptr();
            (*array_header).used_count = new_count as u32;
            (*array_header).element_count = new_count as u32;
            (*array_header).next_key = next_number as i64;
            (*array_header).pointer_place = 0;
            // Of a table with nothing in it neither says anything.
            (*array_header).key_marks = if new_count == 0 {
                0
            } else if next_number == 0 {
                TEXT_KEYS_MARK
            } else if next_number == new_count as u64 {
                NUMBER_KEYS_MARK
            } else {
                0
            };
            self.clear_index();
            self.fill_index(new_count);
        }
    }

    /// Room for values more before the first one of a list or a small
    /// table, for [`Self::write_front`].
    #[inline(always)]
    pub fn open_front(&mut self, added_count: usize) -> bool {
        let array_header = self.find_view().find_header();
        let whole_count = array_header.used_count as usize + added_count;
        if self.is_quick_list() {
            return whole_count != 0
                && (whole_count <= array_header.room_count as usize
                    || self.make_list_room(whole_count).is_ok());
        }
        array_header.used_count != 0
            && whole_count <= array_header.room_count as usize
            && self.is_quick_table()
    }

    /// Puts these values before the first one, where
    /// [`Self::open_front`] made room for them: their cells have none then.
    #[inline(always)]
    pub fn write_front(&mut self, new_items: &mut [ItemValue]) {
        let added_count = new_items.len();
        let array_view = self.find_view();
        if !array_view.is_list() {
            return self.write_table_front(new_items);
        }
        // Safety: a list of the caller's own with room for them, whose
        // others move once.
        unsafe {
            let item_start = array_view.find_items();
            let old_count = array_view.count_places();
            move_item_bytes(item_start, item_start.add(added_count), old_count);
            for (value_index, new_item) in new_items.iter_mut().enumerate() {
                let item_value = core::mem::replace(new_item, ItemValue::NO_VALUE);
                item_start.add(value_index).write(item_value);
            }
            let whole_count = (old_count + added_count) as u32;
            self.write_list_end(whole_count, find_room_marks(whole_count));
        }
    }

    #[inline(never)]
    fn write_table_front(&mut self, new_items: &mut [ItemValue]) {
        self.find_view().find_index();
        // Safety: a table of the caller's own with room for them.
        unsafe {
            self.move_table_places(0, new_items.len());
            let item_start = self.find_view().find_items();
            for (value_index, new_item) in new_items.iter_mut().enumerate() {
                let item_value = core::mem::replace(new_item, ItemValue::NO_VALUE);
                item_start.add(value_index).write(item_value);
            }
        }
    }

    /// [`Self::replace_run`] of a list, with copies of values none of which
    /// is a reference: the elements taken out, or `null` when the caller
    /// wants none.
    #[inline(always)]
    pub fn splice_quickly(
        &mut self,
        element_run: ElementRun,
        new_items: &[ItemValue],
        wants_removed: bool,
    ) -> Option<ItemValue> {
        let ElementRun {
            first_element,
            element_count: run_count,
        } = element_run;
        let old_count = self.find_view().count_places();
        let whole_count = old_count - run_count.min(old_count) + new_items.len();
        if whole_count == 0 || !self.is_quick_list() {
            return None;
        }
        let removed_list = if !wants_removed {
            None
        } else if run_count == 0 {
            Some(ArrayValue::create_empty())
        } else {
            Some(ArrayValue::create_with_room(false, run_count)?)
        };
        if whole_count > self.find_view().find_header().room_count as usize {
            self.make_list_room(whole_count).ok()?;
        }
        // Safety: a list of the caller's own with room for as many: the
        // values of the run are taken, those after it move once, and the
        // new ones are written where nothing is.
        unsafe {
            let run_start = self.find_view().find_items().add(first_element);
            match &removed_list {
                Some(removed_list) if run_count != 0 => {
                    let removed_items = core::slice::from_raw_parts(run_start, run_count);
                    copy_item_bytes(removed_items, removed_list.find_view().find_items());
                    let removed_header = removed_list.header_address.as_ptr();
                    (*removed_header).used_count = run_count as u32;
                    (*removed_header).element_count = run_count as u32;
                    (*removed_header).next_key = run_count as i64;
                }
                Some(_) => {}
                None => {
                    for run_index in 0..run_count {
                        drop(ItemValue::take_from(run_start.add(run_index)));
                    }
                }
            }
            move_item_bytes(
                run_start.add(run_count),
                run_start.add(new_items.len()),
                old_count - first_element - run_count,
            );
            copy_item_bytes(new_items, run_start);
            if has_block_items(new_items) {
                new_items
                    .iter()
                    .filter(|new_item| new_item.is_block())
                    .for_each(ItemValue::count_use);
            }
            self.write_list_end(whole_count as u32, find_room_marks(whole_count as u32));
        }
        Some(match removed_list {
            Some(removed_list) => ItemValue::create_array(removed_list),
            None => ItemValue::NULL_VALUE,
        })
    }
}

/// An element taken out of its array, as the value a function gives.
fn settle_taken(taken_item: ItemValue) -> ItemValue {
    if taken_item.is_reference() {
        taken_item.see_through().clone()
    } else {
        taken_item
    }
}
