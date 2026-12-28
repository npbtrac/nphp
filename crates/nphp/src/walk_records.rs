//! The `foreach` loops by reference that run (epic 19, story 3): where
//! each is in its array. Such a loop walks the variable's array as it is
//! at each turn, so its place is kept apart from the array, and follows
//! the array's elements where they are moved (PHP's `HashTableIterator`).
//!
//! A record is 40 bytes, kept while its loop runs; the last one started
//! is found first. Copies made of the array meanwhile are kept beside it,
//! 32 bytes each, as the variable may have any of them at the next turn
//! (PHP's `next_copy`). Both modes compile this file.

use crate::array_blocks::ArrayFailure;
use crate::array_items::{
    ItemValue, allocate_bytes, read_walk_record, release_bytes, write_walk_record,
};
use crate::reference_blocks::ReferenceValue;

/// One loop that runs.
#[repr(C)]
pub struct WalkRecord {
    /// The loop that started before it; null for none.
    outer_record: *mut WalkRecord,
    /// The array it walked last, then the copies made of it since: the
    /// variable may have any of them at the next turn.
    own_place: WalkPlace,
}

/// Where a loop goes on when its variable has the array at `array_address`.
#[repr(C)]
struct WalkPlace {
    /// The same loop's in another array; null for none.
    next_copy: *mut WalkPlace,
    /// Nothing is read there: the array may be gone. 0 before the first
    /// turn.
    array_address: u64,
    /// Where the loop looks for its next element.
    next_place: usize,
    /// Where its last element was.
    last_place: usize,
}

const RECORD_SIZE: usize = size_of::<WalkRecord>();
const COPY_SIZE: usize = size_of::<WalkPlace>();
/// The address of an array that is gone: that of no array.
const GONE_ADDRESS: u64 = 1;
const NO_PLACE: usize = usize::MAX;

/// Why a loop has no next turn.
pub enum WalkEnd {
    LastElement,
    /// The variable has another value than an array now.
    OtherValue,
    ArrayFailed(ArrayFailure),
}

/// A record for a loop that starts, as its address; `None` past a memory
/// limit.
pub fn start_walk() -> Option<u64> {
    let walk_record = allocate_bytes(RECORD_SIZE) as *mut WalkRecord;
    if walk_record.is_null() {
        return None;
    }
    // Safety: the memory was just given, for this.
    unsafe {
        walk_record.write(WalkRecord {
            outer_record: read_walk_record(),
            own_place: WalkPlace {
                next_copy: core::ptr::null_mut(),
                array_address: 0,
                next_place: 0,
                last_place: NO_PLACE,
            },
        });
    }
    write_walk_record(walk_record);
    Some(walk_record as u64)
}

/// The next turn of a loop whose variable `value_item` and last element
/// are the only uses of their reference, when nothing happened to the array
/// since and no copy of it was made: the reference goes on to the next element, and its value to the
/// last one. The next element's place; `None`, with nothing done, for
/// [`find_next`].
///
/// # Safety
/// The address is of [`start_walk`], for a loop that did not end.
#[inline(always)]
pub unsafe fn turn_quickly(
    record_address: u64,
    held_value: &mut ItemValue,
    value_item: &ItemValue,
) -> Option<usize> {
    // Safety: the caller's promise.
    let own_place = unsafe { &mut (*(record_address as *mut WalkRecord)).own_place };
    let walked_array = held_value.find_array_mut()?;
    let array_view = walked_array.find_view();
    let (last_place, next_place) = (own_place.last_place, own_place.next_place);
    let place_count = array_view.count_places();
    if array_view.find_address() != own_place.array_address
        || !own_place.next_copy.is_null()
        || !walked_array.is_unshared()
        || !walked_array.is_walked()
        || last_place >= place_count
        || next_place >= place_count
    {
        return None;
    }
    let loop_value = value_item.view_reference()?;
    let place_items = array_view.find_items();
    // Safety: both places are below the count of an array of the caller's
    // own, whose values nothing looks at meanwhile: each of the three goes
    // on whole.
    unsafe {
        let last_item = place_items.add(last_place);
        let next_item = place_items.add(next_place);
        let is_same = (*last_item)
            .view_reference()
            .is_some_and(|last_value| last_value.is_same_reference(loop_value));
        if !is_same
            || !loop_value.is_used_twice()
            || (*next_item).is_unset()
            || (*next_item).is_reference()
        {
            return None;
        }
        let reference_item = last_item.read();
        last_item.write(loop_value.find_value_mut().replace(next_item.read()));
        next_item.write(reference_item);
    }
    own_place.last_place = next_place;
    own_place.next_place = next_place + 1;
    Some(next_place)
}

/// The start of a loop whose turns only calculate with numbers: the
/// first element, when it is a number, in an array made the variable's
/// own; `None` for [`find_next`]. Such turns change the elements where they
/// are, with no reference: nothing can look at them meanwhile.
pub fn start_plain_walk(held_value: &mut ItemValue) -> Option<ItemValue> {
    let walked_array = held_value.find_array_mut()?;
    walked_array.make_own().ok()?;
    walked_array.settle_references();
    walked_array.read_place_number(0)
}

/// After the last of those turns, at `place_index`: that element is a
/// reference, a use of which it gives for the loop's variable, and
/// [`find_next`] goes on after it. `None` past a memory limit.
///
/// # Safety
/// The address is of [`start_walk`], for a loop that did not end.
#[cold]
#[inline(never)]
pub unsafe fn end_plain_walk(
    record_address: u64,
    held_value: &mut ItemValue,
    place_index: usize,
) -> Option<ReferenceValue> {
    // Safety: the caller's promise.
    let own_place = unsafe { &mut (*(record_address as *mut WalkRecord)).own_place };
    let walked_array = held_value.find_array_mut()?;
    let shared_value = walked_array.share_place(place_index)?;
    let array_address = walked_array.find_view().find_address();
    if !walked_array.is_walked() {
        forget_array(array_address);
    }
    walked_array.mark_walked(true);
    own_place.array_address = array_address;
    own_place.next_place = place_index + 1;
    own_place.last_place = place_index;
    Some(shared_value)
}

/// The next element of the array `held_value`, the walked variable's: a use of
/// the reference it is made, and its place. The caller gives it to the
/// loop's variable, then calls [`settle_last`].
///
/// # Safety
/// The address is of [`start_walk`], for a loop that did not end.
pub unsafe fn find_next(
    record_address: u64,
    held_value: &mut ItemValue,
) -> Result<(ReferenceValue, usize), WalkEnd> {
    // Safety: the caller's promise.
    let walk_record = unsafe { &mut *(record_address as *mut WalkRecord) };
    let Some(walked_array) = held_value.find_array_mut() else {
        return Err(WalkEnd::OtherValue);
    };
    let is_first = walk_record.own_place.array_address == 0;
    let old_address = walked_array.find_view().find_address();
    // An array the loop was in stays the same one, as in PHP: a copy the
    // loop's code made of it gets what the loop changes, until either is
    // written.
    let is_known = walked_array.is_walked()
        && (old_address == walk_record.own_place.array_address
            || walk_record.take_copy(old_address));
    if !is_known {
        // Another array than the one of the last turn: PHP goes on where
        // that one's own pointer is.
        walk_record.forget_copies();
        walk_record.own_place.array_address = GONE_ADDRESS;
        walked_array.make_own().map_err(WalkEnd::ArrayFailed)?;
        if is_first {
            walked_array.settle_references();
        }
        let array_view = walked_array.find_view();
        if !walked_array.is_walked() {
            forget_array(array_view.find_address());
        }
        walk_record.own_place.next_place = if is_first {
            0
        } else {
            array_view.find_pointer_place()
        };
        walk_record.own_place.last_place = NO_PLACE;
        walk_record.own_place.array_address = array_view.find_address();
    }
    let Some(place_index) = walked_array
        .find_view()
        .find_next_place(walk_record.own_place.next_place)
    else {
        walked_array.mark_walked(has_other_walk(walk_record));
        return Err(WalkEnd::LastElement);
    };
    walked_array.mark_walked(true);
    walk_record.own_place.next_place = place_index + 1;
    let shared_value = walked_array
        .share_walked_place(place_index)
        .ok_or(WalkEnd::ArrayFailed(ArrayFailure::MemoryShortage))?;
    Ok((shared_value, place_index))
}

/// Whether another loop is in the array `walk_record`'s was in.
#[cold]
fn has_other_walk(walk_record: &WalkRecord) -> bool {
    let mut next_record = read_walk_record();
    while !next_record.is_null() {
        // Safety: the records kept are live, and none is changed here.
        unsafe {
            if !core::ptr::eq(next_record, walk_record)
                && !find_place(next_record, walk_record.own_place.array_address).is_null()
            {
                return true;
            }
            next_record = (*next_record).outer_record;
        }
    }
    false
}

/// Once the loop's variable has the element at `place_index`: the one it
/// had before is a value like any other again, when nothing else is it.
///
/// # Safety
/// As [`find_next`].
pub unsafe fn settle_last(record_address: u64, held_value: &mut ItemValue, place_index: usize) {
    // Safety: as in [`find_next`].
    let own_place = unsafe { &mut (*(record_address as *mut WalkRecord)).own_place };
    let last_place = core::mem::replace(&mut own_place.last_place, place_index);
    if last_place != NO_PLACE
        && last_place != place_index
        && let Some(walked_array) = held_value.find_array_mut()
        && walked_array.find_view().find_address() == own_place.array_address
    {
        walked_array.settle_place(last_place);
    }
}

/// Forgets a loop that ended.
///
/// # Safety
/// The address is of [`start_walk`], for a loop that did not end; or 0.
pub unsafe fn end_walk(record_address: u64) {
    if record_address == 0 {
        return;
    }
    let ended_record = record_address as *mut WalkRecord;
    // Safety: the records kept are live, each freed once.
    unsafe {
        (*ended_record).forget_copies();
        let outer_record = (*ended_record).outer_record;
        let mut inner_record = read_walk_record();
        if inner_record == ended_record {
            write_walk_record(outer_record);
        } else {
            // A `goto` out of a loop leaves its record before others.
            while !inner_record.is_null() && (*inner_record).outer_record != ended_record {
                inner_record = (*inner_record).outer_record;
            }
            if !inner_record.is_null() {
                (*inner_record).outer_record = outer_record;
            }
        }
        release_bytes(record_address as *mut u8, RECORD_SIZE);
    }
}

/// Forgets every loop: those of a script that stopped inside one.
#[cfg(not(nphp_runtime))]
pub fn forget_walks() {
    loop {
        let last_record = read_walk_record();
        if last_record.is_null() {
            return;
        }
        // Safety: a record kept is live.
        unsafe { end_walk(last_record as u64) };
    }
}

/// Tells the loops that walk the array at `old_address` that it is at
/// `new_address` now, or that a copy of it is (`is_copy`), and that each
/// of its places is where `find_new_place` says.
#[cold]
#[inline(never)]
pub fn move_walk_records(
    (old_address, new_address, is_copy): (u64, u64, bool),
    find_new_place: &dyn Fn(usize) -> usize,
) {
    if new_address != old_address {
        forget_array(new_address);
    }
    let mut next_record = read_walk_record();
    while !next_record.is_null() {
        // Safety: the records kept and their places are live, and nothing
        // else uses one while an array is moved.
        unsafe {
            let mut walk_place = find_place(next_record, old_address);
            if !walk_place.is_null() {
                let new_next = find_new_place((*walk_place).next_place);
                let new_last = match (*walk_place).last_place {
                    NO_PLACE => NO_PLACE,
                    old_last => find_new_place(old_last),
                };
                if is_copy {
                    walk_place = add_copy(next_record);
                }
                if !walk_place.is_null() {
                    (*walk_place).array_address = new_address;
                    (*walk_place).next_place = new_next;
                    (*walk_place).last_place = new_last;
                }
            }
            next_record = (*next_record).outer_record;
        }
    }
}

/// A loop's place in the array at `array_address`; null when it is not in it.
///
/// # Safety
/// The record is live, as those kept are, with the copies it has.
#[inline(never)]
unsafe fn find_place(walk_record: *mut WalkRecord, array_address: u64) -> *mut WalkPlace {
    // Safety: the caller's promise.
    unsafe {
        let mut walk_place = &raw mut (*walk_record).own_place;
        while !walk_place.is_null() && (*walk_place).array_address != array_address {
            walk_place = (*walk_place).next_copy;
        }
        walk_place
    }
}

/// A place for one more copy: that of an array that is gone, or a new one.
/// Null past a memory limit: the script's next array stops it.
///
/// # Safety
/// As [`find_place`].
unsafe fn add_copy(walk_record: *mut WalkRecord) -> *mut WalkPlace {
    // Safety: the caller's promise; new memory is written whole by the
    // caller, but for its link, written here.
    unsafe {
        let gone_place = find_place(walk_record, GONE_ADDRESS);
        if !gone_place.is_null() {
            return gone_place;
        }
        let new_place = allocate_bytes(COPY_SIZE) as *mut WalkPlace;
        if !new_place.is_null() {
            (*new_place).next_copy = (*walk_record).own_place.next_copy;
            (*walk_record).own_place.next_copy = new_place;
        }
        new_place
    }
}

/// Before the array at `array_address` is walked, which no loop was in: one
/// that was there before it is gone, and no loop finds it again.
fn forget_array(array_address: u64) {
    let mut next_record = read_walk_record();
    while !next_record.is_null() {
        // Safety: as in [`move_walk_records`].
        unsafe {
            let walk_place = find_place(next_record, array_address);
            if !walk_place.is_null() {
                (*walk_place).array_address = GONE_ADDRESS;
            }
            next_record = (*next_record).outer_record;
        }
    }
}

impl WalkRecord {
    /// Whether the variable has a copy now: the loop goes on in it, and the
    /// other arrays are none of its own any more.
    fn take_copy(&mut self, array_address: u64) -> bool {
        // Safety: the record is live, and its places only its own.
        unsafe {
            let walk_place = find_place(self, array_address);
            if walk_place.is_null() {
                return false;
            }
            self.own_place.array_address = array_address;
            self.own_place.next_place = (*walk_place).next_place;
            self.own_place.last_place = (*walk_place).last_place;
        }
        self.forget_copies();
        true
    }

    #[inline(never)]
    fn forget_copies(&mut self) {
        while !self.own_place.next_copy.is_null() {
            let ended_copy = self.own_place.next_copy;
            // Safety: the copies kept are live, each freed once.
            unsafe {
                self.own_place.next_copy = (*ended_copy).next_copy;
                release_bytes(ended_copy as *mut u8, COPY_SIZE);
            }
        }
    }
}
