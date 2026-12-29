//! The `foreach` loops by reference that run (epic 19, story 3): where
//! each is in its array. Such a loop walks the variable's array as it is
//! at each turn, so its place is kept apart from the array, and follows
//! the array's elements where they are moved (PHP's `HashTableIterator`).
//!
//! A record is 40 bytes, kept while its loop runs; the last one started
//! is found first. Both modes compile this file.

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
    /// The array it walked last, by its address, which nothing is read
    /// at: the array may be gone.
    array_address: u64,
    /// The copy made of that array since; 0 for none.
    copy_address: u64,
    /// Where the loop looks for its next element.
    next_place: usize,
    /// Where its last element was.
    last_place: usize,
}

const RECORD_SIZE: usize = size_of::<WalkRecord>();
/// The place of a last element the array has no more.
pub const NO_PLACE: usize = usize::MAX;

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
            array_address: 0,
            copy_address: 0,
            next_place: 0,
            last_place: NO_PLACE,
        });
    }
    write_walk_record(walk_record);
    Some(walk_record as u64)
}

/// The next turn of a loop whose variable `value_item` and last element
/// are the only uses of their reference, when nothing happened to the array
/// since: the reference goes on to the next element, and its value to the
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
    let walk_record = unsafe { &mut *(record_address as *mut WalkRecord) };
    let walked_array = held_value.find_array_mut()?;
    let array_view = walked_array.find_view();
    let (last_place, next_place) = (walk_record.last_place, walk_record.next_place);
    let place_count = array_view.count_places();
    if array_view.find_address() != walk_record.array_address
        || walk_record.copy_address != 0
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
    walk_record.last_place = next_place;
    walk_record.next_place = next_place + 1;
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
    let walk_record = unsafe { &mut *(record_address as *mut WalkRecord) };
    let walked_array = held_value.find_array_mut()?;
    let shared_value = walked_array.share_place(place_index)?;
    walked_array.mark_walked(true);
    walk_record.array_address = walked_array.find_view().find_address();
    walk_record.copy_address = 0;
    walk_record.next_place = place_index + 1;
    walk_record.last_place = place_index;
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
    let is_first = walk_record.array_address == 0;
    let old_address = walked_array.find_view().find_address();
    // An array the loop was in stays the same one, as in PHP: a copy the
    // loop's code made of it gets what the loop changes, until either is
    // written.
    let is_known = (old_address == walk_record.array_address
        || (walk_record.copy_address != 0 && old_address == walk_record.copy_address))
        && walked_array.is_walked();
    if !is_known {
        // Another array than the one of the last turn: PHP goes on where
        // that one's own pointer is.
        walk_record.next_place = if is_first {
            0
        } else {
            walked_array.find_view().find_pointer_place()
        };
        walk_record.last_place = NO_PLACE;
        walk_record.array_address = old_address;
    }
    if !is_known {
        walked_array.make_own().map_err(WalkEnd::ArrayFailed)?;
    }
    if is_first {
        walked_array.settle_references();
    }
    walk_record.array_address = walked_array.find_view().find_address();
    walk_record.copy_address = 0;
    let Some(place_index) = walked_array
        .find_view()
        .find_next_place(walk_record.next_place)
    else {
        walked_array.mark_walked(has_other_walk(walk_record));
        return Err(WalkEnd::LastElement);
    };
    walked_array.mark_walked(true);
    walk_record.next_place = place_index + 1;
    let shared_value = walked_array
        .share_walked_place(place_index)
        .ok_or(WalkEnd::ArrayFailed(ArrayFailure::MemoryShortage))?;
    Ok((shared_value, place_index))
}

/// Whether another loop is in the array `walk_record`'s was in.
#[cold]
fn has_other_walk(walk_record: &WalkRecord) -> bool {
    let array_address = walk_record.array_address;
    let own_record: *const WalkRecord = walk_record;
    let mut next_record: *const WalkRecord = read_walk_record();
    while !next_record.is_null() {
        // Safety: the records kept are live, and none is changed here.
        let (
            WalkRecord {
                array_address: other_address,
                copy_address,
                ..
            },
            outer_record,
        ) = unsafe { (&*next_record, (*next_record).outer_record) };
        if next_record != own_record
            && (*other_address == array_address || *copy_address == array_address)
        {
            return true;
        }
        next_record = outer_record;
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
    let walk_record = unsafe { &mut *(record_address as *mut WalkRecord) };
    let last_place = core::mem::replace(&mut walk_record.last_place, place_index);
    if last_place != NO_PLACE
        && last_place != place_index
        && let Some(walked_array) = held_value.find_array_mut()
        && walked_array.find_view().find_address() == walk_record.array_address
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
/// of its places is where `find_new_place` says: of the place a loop looks
/// at next, or, given `true`, of that of the element it is at. (It is one
/// function, as the runtime every program carries has a table for each.)
#[cold]
#[inline(never)]
pub fn move_walk_records(
    (old_address, new_address, is_copy): (u64, u64, bool),
    find_new_place: &dyn Fn(usize, bool) -> usize,
) {
    let mut next_record = read_walk_record();
    while !next_record.is_null() {
        // Safety: the records kept are live, and nothing else uses one
        // while an array is moved.
        let walk_record = unsafe { &mut *next_record };
        next_record = walk_record.outer_record;
        if walk_record.array_address != old_address && walk_record.copy_address != old_address {
            continue;
        }
        if is_copy {
            walk_record.array_address = old_address;
            walk_record.copy_address = new_address;
        } else if walk_record.array_address == old_address {
            walk_record.array_address = new_address;
        } else {
            walk_record.copy_address = new_address;
        }
        walk_record.next_place = find_new_place(walk_record.next_place, false);
        if walk_record.last_place != NO_PLACE {
            walk_record.last_place = find_new_place(walk_record.last_place, true);
        }
    }
}
