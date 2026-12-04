//! PHP arrays: ordered hash maps with copy-on-write.
//!
//! A [`PhpArray`] is a handle to shared storage (`Rc`). Cloning the handle
//! is cheap; the first change through a shared handle copies the storage
//! (`Rc::make_mut`), as PHP separates an array on write.
//!
//! The storage has two forms, like php-src's `HashTable`:
//!
//! - a packed list: the keys are `0..n-1` in order, so the values sit in a
//!   plain `Vec` and no key is hashed;
//! - a hashed table: a `Vec` of slots in insertion order plus a `HashMap`
//!   from key to slot. Removing an element leaves an empty slot (a
//!   tombstone) so the others keep their order; the slots are compacted
//!   when more than half of them are empty.
//!
//! The internal pointer (`current()`, `next()`, ...) is a slot position,
//! as `nInternalPointer` is in php-src. It always points at a live slot or
//! one past the last slot ("past the end"); an element appended while the
//! pointer is past the end therefore becomes the current element, as in
//! PHP.

use std::fmt;
use std::rc::Rc;

use crate::cycle_collector::{self, RootMark};
use crate::fast_hash::FastHashMap;
use crate::php_string::PhpString;
use crate::php_value::PhpValue;

/// An array key. PHP keys are ints or strings; any other key is converted
/// first (see [`ArrayKey::create_from_string`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ArrayKey {
    Int(i64),
    String(PhpString),
}

impl ArrayKey {
    /// The key PHP uses for a string key: a string that is a canonical
    /// decimal integer within the int range (`"0"`, `"42"`, `"-7"`, but not
    /// `"042"`, `"+1"`, `"1.0"`, `" 1"` or `"-0"`) becomes an int key.
    pub fn create_from_string(string_key: PhpString) -> ArrayKey {
        match parse_canonical_integer(string_key.get_byte_slice()) {
            Some(int_key) => ArrayKey::Int(int_key),
            None => ArrayKey::String(string_key),
        }
    }
}

impl From<i64> for ArrayKey {
    fn from(int_key: i64) -> Self {
        ArrayKey::Int(int_key)
    }
}

impl From<&str> for ArrayKey {
    /// Applies PHP's numeric-string rule, like `$array["42"]`.
    fn from(text_key: &str) -> Self {
        ArrayKey::create_from_string(PhpString::from(text_key))
    }
}

/// Returned when `$array[] = ...` can't pick a key because the next one
/// would be beyond `PHP_INT_MAX`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArrayFullError;

/// A PHP array. Cloning is cheap: clones share storage until one of them is
/// changed, and that one then gets its own copy (copy-on-write).
#[derive(Clone, Default)]
pub struct PhpArray {
    array_storage: Rc<ArrayStorage>,
}

impl PhpArray {
    pub fn create_empty() -> Self {
        Self::default()
    }

    /// Builds a list `[0 => a, 1 => b, ...]`.
    pub fn create_list(value_items: Vec<PhpValue>) -> Self {
        let next_free_index = if value_items.is_empty() {
            UNUSED_NEXT_INDEX
        } else {
            value_items.len() as i64
        };
        Self {
            array_storage: Rc::new(ArrayStorage {
                array_layout: ArrayLayout::PackedList(value_items),
                next_free_index,
                pointer_position: 0,
                iterator_count: 0,
                copied_from_id: 0,
                root_mark: RootMark::default(),
            }),
        }
    }

    /// The number of elements (`count()`).
    pub fn get_length(&self) -> usize {
        match &self.array_storage.array_layout {
            ArrayLayout::PackedList(value_items) => value_items.len(),
            ArrayLayout::HashedTable(hashed_table) => hashed_table.element_count,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.get_length() == 0
    }

    pub fn get_value(&self, array_key: &ArrayKey) -> Option<&PhpValue> {
        let slot_position = self.array_storage.find_slot_position(array_key)?;
        self.array_storage.get_slot_value(slot_position)
    }

    /// Mutable access to an element, copying shared storage first.
    pub fn get_value_mut(&mut self, array_key: &ArrayKey) -> Option<&mut PhpValue> {
        let slot_position = self.array_storage.find_slot_position(array_key)?;
        let array_storage = Rc::make_mut(&mut self.array_storage);
        match &mut array_storage.array_layout {
            ArrayLayout::PackedList(value_items) => value_items.get_mut(slot_position),
            ArrayLayout::HashedTable(hashed_table) => hashed_table.slot_items[slot_position]
                .as_mut()
                .map(|hashed_entry| &mut hashed_entry.entry_value),
        }
    }

    pub fn contains_key(&self, array_key: &ArrayKey) -> bool {
        self.array_storage.find_slot_position(array_key).is_some()
    }

    /// `$array[$key] = $value`: replaces in place (keeping the position) or
    /// appends at the end.
    pub fn set_value(&mut self, array_key: ArrayKey, new_value: PhpValue) {
        let array_storage = Rc::make_mut(&mut self.array_storage);
        if let ArrayKey::Int(int_key) = array_key {
            array_storage.record_used_index(int_key);
        }
        array_storage.store_value(array_key, new_value);
    }

    /// `$array[] = $value`, using the next free int key.
    pub fn push_value(&mut self, new_value: PhpValue) -> Result<i64, ArrayFullError> {
        let next_index = self.get_next_free_index();
        if self.contains_key(&ArrayKey::Int(next_index)) {
            // Only possible once PHP_INT_MAX has been used: the next free
            // index stays clamped at PHP_INT_MAX.
            return Err(ArrayFullError);
        }
        self.set_value(ArrayKey::Int(next_index), new_value);
        Ok(next_index)
    }

    /// `unset($array[$key])`; returns the removed value.
    pub fn remove_value(&mut self, array_key: &ArrayKey) -> Option<PhpValue> {
        let slot_position = self.array_storage.find_slot_position(array_key)?;
        let array_storage = Rc::make_mut(&mut self.array_storage);
        Some(array_storage.remove_slot(slot_position))
    }

    /// The key `$array[] = ...` would use next.
    pub fn get_next_free_index(&self) -> i64 {
        match self.array_storage.next_free_index {
            UNUSED_NEXT_INDEX => 0,
            next_free_index => next_free_index,
        }
    }

    /// Sets the key `$array[] = ...` uses next: `array_pop()` gives back
    /// the key it removed when that was the last one used.
    pub fn set_next_free_index(&mut self, next_free_index: i64) {
        Rc::make_mut(&mut self.array_storage).next_free_index = next_free_index;
    }

    /// The last element, found from the end: removing elements trims the
    /// holes at the end, so this doesn't walk the array (`array_pop()`).
    pub fn find_last_entry(&self) -> Option<(ArrayKey, &PhpValue)> {
        (0..self.array_storage.get_slot_count())
            .rev()
            .find_map(|slot_position| self.array_storage.get_slot_entry(slot_position))
    }

    /// Every element in order.
    pub fn iterate_entry_items(&self) -> impl Iterator<Item = (ArrayKey, &PhpValue)> + '_ {
        match &self.array_storage.array_layout {
            ArrayLayout::PackedList(value_items) => {
                EntryItemIterator::PackedList(value_items.iter().enumerate())
            }
            ArrayLayout::HashedTable(hashed_table) => {
                EntryItemIterator::HashedTable(hashed_table.slot_items.iter())
            }
        }
    }

    /// An identity for the array's storage, to notice recursion (an array
    /// that contains itself through a reference).
    pub fn get_storage_id(&self) -> usize {
        Rc::as_ptr(&self.array_storage) as usize
    }

    /// Whether this array's storage was copied, on its first change, from
    /// the storage `storage_id` while loops were walking that one.
    pub fn is_copy_of(&self, storage_id: usize) -> bool {
        self.array_storage.copied_from_id == storage_id
    }

    /// The position of the internal pointer (`current()`), for iterators
    /// that move to a replaced array.
    pub fn get_pointer_position(&self) -> usize {
        self.array_storage.pointer_position
    }

    /// Marks the start of a `foreach` by reference over this array: until
    /// [`PhpArray::end_iteration`], element positions stay valid when
    /// elements are removed (holes are kept).
    pub fn begin_iteration(&mut self) {
        Rc::make_mut(&mut self.array_storage).iterator_count += 1;
    }

    /// Marks the end of a `foreach` by reference.
    pub fn end_iteration(&mut self) {
        let array_storage = Rc::make_mut(&mut self.array_storage);
        array_storage.iterator_count = array_storage.iterator_count.saturating_sub(1);
    }

    /// The position of the element with this key, for iterating by
    /// position (see [`PhpArray::get_entry_at_position`]). Positions of
    /// other elements stay valid while elements are added; removing many
    /// elements can renumber them.
    pub fn find_entry_position(&self, array_key: &ArrayKey) -> Option<usize> {
        self.array_storage.find_slot_position(array_key)
    }

    /// The first element position at or after `start_position`, or `None`
    /// past the last element.
    pub fn find_next_position(&self, start_position: usize) -> Option<usize> {
        let live_position = self.array_storage.find_live_position_from(start_position);
        (live_position < self.array_storage.get_slot_count()).then_some(live_position)
    }

    /// The element at a position from [`PhpArray::find_next_position`].
    pub fn get_entry_at_position(&self, slot_position: usize) -> Option<(ArrayKey, &PhpValue)> {
        self.array_storage.get_slot_entry(slot_position)
    }

    /// Mutable access to the element at a position, copying shared storage
    /// first.
    pub fn get_value_mut_at_position(&mut self, slot_position: usize) -> Option<&mut PhpValue> {
        if !self.array_storage.is_live_slot(slot_position) {
            return None;
        }
        let array_storage = Rc::make_mut(&mut self.array_storage);
        match &mut array_storage.array_layout {
            ArrayLayout::PackedList(value_items) => value_items.get_mut(slot_position),
            ArrayLayout::HashedTable(hashed_table) => hashed_table
                .slot_items
                .get_mut(slot_position)?
                .as_mut()
                .map(|hashed_entry| &mut hashed_entry.entry_value),
        }
    }

    /// Whether both arrays share the same storage.
    pub fn is_same_storage(&self, other_array: &PhpArray) -> bool {
        Rc::ptr_eq(&self.array_storage, &other_array.array_storage)
    }

    /// Whether the array is stored in the compact list form.
    pub fn is_packed_list(&self) -> bool {
        matches!(self.array_storage.array_layout, ArrayLayout::PackedList(_))
    }

    /// The internal pointer (`current()`, `key()`, `next()`, `prev()`,
    /// `reset()`, `end()`): the element it points at, if any.
    pub fn get_current_entry(&self) -> Option<(ArrayKey, &PhpValue)> {
        let array_storage = &*self.array_storage;
        let slot_position = array_storage.find_live_position_from(array_storage.pointer_position);
        array_storage.get_slot_entry(slot_position)
    }

    /// `next()`: moves to the following element, or past the end.
    pub fn move_pointer_forward(&mut self) {
        let array_storage = Rc::make_mut(&mut self.array_storage);
        let slot_count = array_storage.get_slot_count();
        let current_position =
            array_storage.find_live_position_from(array_storage.pointer_position);
        if current_position < slot_count {
            array_storage.pointer_position =
                array_storage.find_live_position_from(current_position + 1);
        }
    }

    /// `prev()`: moves to the preceding element; from the first element it
    /// moves past the end, as PHP does.
    pub fn move_pointer_backward(&mut self) {
        let array_storage = Rc::make_mut(&mut self.array_storage);
        let slot_count = array_storage.get_slot_count();
        let current_position =
            array_storage.find_live_position_from(array_storage.pointer_position);
        if current_position < slot_count {
            array_storage.pointer_position = array_storage
                .find_live_position_before(current_position)
                .unwrap_or(slot_count);
        }
    }

    /// `reset()`: moves to the first element.
    pub fn reset_pointer(&mut self) {
        let array_storage = Rc::make_mut(&mut self.array_storage);
        array_storage.pointer_position = array_storage.find_live_position_from(0);
    }

    /// `end()`: moves to the last element.
    pub fn move_pointer_to_end(&mut self) {
        let array_storage = Rc::make_mut(&mut self.array_storage);
        let slot_count = array_storage.get_slot_count();
        array_storage.pointer_position = array_storage
            .find_live_position_before(slot_count)
            .unwrap_or(slot_count);
    }
}

impl fmt::Debug for PhpArray {
    fn fmt(&self, output_formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        output_formatter
            .debug_map()
            .entries(self.iterate_entry_items())
            .finish()
    }
}

/// php-src's `nNextFreeElement` starts at `ZEND_LONG_MIN`, meaning "no int
/// key used yet": `$array[]` then uses 0, and any int key (even a negative
/// one) moves it to that key plus one.
const UNUSED_NEXT_INDEX: i64 = i64::MIN;

/// Compaction only runs on tables with at least this many slots.
const COMPACTION_MIN_SLOT_COUNT: usize = 16;

/// The shared storage behind a [`PhpArray`].
pub(crate) struct ArrayStorage {
    array_layout: ArrayLayout,
    next_free_index: i64,
    /// A live slot, or the slot count when past the end.
    pointer_position: usize,
    /// How many `foreach` loops by reference are walking this array by
    /// position. While any are, removing elements leaves holes instead of
    /// moving other elements, so their positions stay valid (php-src's
    /// `HT_HAS_ITERATORS`).
    iterator_count: u32,
    /// When this storage was copied (copy-on-write) from one that loops
    /// were walking, the id of that one, so they can continue on the copy
    /// at the same position (php-src's `zend_array_dup_ht_iterators`).
    copied_from_id: usize,
    /// Where the cycle collector's root buffer holds this array, if it
    /// does (see [`crate::cycle_collector`]).
    pub(crate) root_mark: RootMark,
}

enum ArrayLayout {
    /// Keys `0..n-1` in order: the key of a value is its position.
    PackedList(Vec<PhpValue>),
    HashedTable(HashedTable),
}

#[derive(Clone)]
struct HashedTable {
    /// Elements in insertion order; `None` marks a removed element.
    slot_items: Vec<Option<HashedEntry>>,
    key_position_map: FastHashMap<ArrayKey, usize>,
    element_count: usize,
}

#[derive(Clone)]
struct HashedEntry {
    entry_key: ArrayKey,
    entry_value: PhpValue,
}

impl ArrayStorage {
    fn get_slot_count(&self) -> usize {
        match &self.array_layout {
            ArrayLayout::PackedList(value_items) => value_items.len(),
            ArrayLayout::HashedTable(hashed_table) => hashed_table.slot_items.len(),
        }
    }

    fn find_slot_position(&self, array_key: &ArrayKey) -> Option<usize> {
        match &self.array_layout {
            ArrayLayout::PackedList(value_items) => match array_key {
                ArrayKey::Int(int_key) => usize::try_from(*int_key)
                    .ok()
                    .filter(|slot_position| *slot_position < value_items.len()),
                ArrayKey::String(_) => None,
            },
            ArrayLayout::HashedTable(hashed_table) => {
                hashed_table.key_position_map.get(array_key).copied()
            }
        }
    }

    fn is_live_slot(&self, slot_position: usize) -> bool {
        match &self.array_layout {
            ArrayLayout::PackedList(value_items) => slot_position < value_items.len(),
            ArrayLayout::HashedTable(hashed_table) => {
                matches!(hashed_table.slot_items.get(slot_position), Some(Some(_)))
            }
        }
    }

    fn get_slot_value(&self, slot_position: usize) -> Option<&PhpValue> {
        match &self.array_layout {
            ArrayLayout::PackedList(value_items) => value_items.get(slot_position),
            ArrayLayout::HashedTable(hashed_table) => hashed_table
                .slot_items
                .get(slot_position)?
                .as_ref()
                .map(|hashed_entry| &hashed_entry.entry_value),
        }
    }

    fn get_slot_entry(&self, slot_position: usize) -> Option<(ArrayKey, &PhpValue)> {
        match &self.array_layout {
            ArrayLayout::PackedList(value_items) => value_items
                .get(slot_position)
                .map(|slot_value| (ArrayKey::Int(slot_position as i64), slot_value)),
            ArrayLayout::HashedTable(hashed_table) => hashed_table
                .slot_items
                .get(slot_position)?
                .as_ref()
                .map(|hashed_entry| (hashed_entry.entry_key.clone(), &hashed_entry.entry_value)),
        }
    }

    /// The first live slot at or after `start_position`, or the slot count.
    fn find_live_position_from(&self, start_position: usize) -> usize {
        let slot_count = self.get_slot_count();
        (start_position..slot_count)
            .find(|slot_position| self.is_live_slot(*slot_position))
            .unwrap_or(slot_count)
    }

    /// The last live slot before `end_position`.
    fn find_live_position_before(&self, end_position: usize) -> Option<usize> {
        (0..end_position)
            .rev()
            .find(|slot_position| self.is_live_slot(*slot_position))
    }

    /// Updates `nNextFreeElement` after `int_key` is written, as
    /// `_zend_hash_index_add_or_update_i` does.
    fn record_used_index(&mut self, int_key: i64) {
        if int_key >= self.next_free_index {
            self.next_free_index = int_key.saturating_add(1);
        }
    }

    fn store_value(&mut self, array_key: ArrayKey, new_value: PhpValue) {
        if let ArrayLayout::PackedList(value_items) = &mut self.array_layout {
            match array_key {
                ArrayKey::Int(int_key)
                    if int_key >= 0 && (int_key as u64) < value_items.len() as u64 =>
                {
                    value_items[int_key as usize] = new_value;
                    return;
                }
                ArrayKey::Int(int_key)
                    if int_key >= 0 && int_key as u64 == value_items.len() as u64 =>
                {
                    value_items.push(new_value);
                    return;
                }
                _ => self.convert_to_hashed(),
            }
        }
        let ArrayLayout::HashedTable(hashed_table) = &mut self.array_layout else {
            unreachable!("the array was converted to a hashed table above");
        };
        if let Some(&slot_position) = hashed_table.key_position_map.get(&array_key) {
            if let Some(hashed_entry) = &mut hashed_table.slot_items[slot_position] {
                hashed_entry.entry_value = new_value;
            }
            return;
        }
        if self.iterator_count == 0 {
            hashed_table.compact_if_sparse(&mut self.pointer_position);
        }
        let slot_position = hashed_table.slot_items.len();
        hashed_table
            .key_position_map
            .insert(array_key.clone(), slot_position);
        hashed_table.slot_items.push(Some(HashedEntry {
            entry_key: array_key,
            entry_value: new_value,
        }));
        hashed_table.element_count += 1;
    }

    /// Removes the element in a slot known to be live, moving the pointer
    /// off it as `_zend_hash_del_el_ex` does.
    fn remove_slot(&mut self, slot_position: usize) -> PhpValue {
        if let ArrayLayout::PackedList(value_items) = &mut self.array_layout {
            if slot_position + 1 == value_items.len() && self.iterator_count == 0 {
                let removed_value = value_items.pop().unwrap_or_default();
                self.pointer_position = self.pointer_position.min(value_items.len());
                return removed_value;
            }
            self.convert_to_hashed();
        }
        let ArrayLayout::HashedTable(hashed_table) = &mut self.array_layout else {
            unreachable!("the array was converted to a hashed table above");
        };
        let removed_entry = hashed_table.slot_items[slot_position]
            .take()
            .expect("remove_slot is called with a live slot");
        hashed_table
            .key_position_map
            .remove(&removed_entry.entry_key);
        hashed_table.element_count -= 1;
        if self.pointer_position == slot_position {
            self.pointer_position = (slot_position + 1..hashed_table.slot_items.len())
                .find(|next_position| hashed_table.slot_items[*next_position].is_some())
                .unwrap_or(hashed_table.slot_items.len());
        }
        if self.iterator_count == 0 {
            while matches!(hashed_table.slot_items.last(), Some(None)) {
                hashed_table.slot_items.pop();
            }
            self.pointer_position = self.pointer_position.min(hashed_table.slot_items.len());
            hashed_table.compact_if_sparse(&mut self.pointer_position);
        }
        removed_entry.entry_value
    }

    /// Turns a packed list into a hashed table with the same slot
    /// positions, so the internal pointer stays valid.
    fn convert_to_hashed(&mut self) {
        let ArrayLayout::PackedList(value_items) = &mut self.array_layout else {
            return;
        };
        let value_items = std::mem::take(value_items);
        let mut key_position_map =
            FastHashMap::with_capacity_and_hasher(value_items.len(), Default::default());
        let slot_items: Vec<Option<HashedEntry>> = value_items
            .into_iter()
            .enumerate()
            .map(|(slot_position, entry_value)| {
                let entry_key = ArrayKey::Int(slot_position as i64);
                key_position_map.insert(entry_key.clone(), slot_position);
                Some(HashedEntry {
                    entry_key,
                    entry_value,
                })
            })
            .collect();
        self.array_layout = ArrayLayout::HashedTable(HashedTable {
            element_count: slot_items.len(),
            slot_items,
            key_position_map,
        });
    }
}

impl Default for ArrayStorage {
    fn default() -> Self {
        Self {
            array_layout: ArrayLayout::PackedList(Vec::new()),
            next_free_index: UNUSED_NEXT_INDEX,
            pointer_position: 0,
            iterator_count: 0,
            copied_from_id: 0,
            root_mark: RootMark::default(),
        }
    }
}

impl Clone for ArrayStorage {
    /// The copy made when a shared array is changed (`zend_array_dup`): a
    /// reference no one else is bound to (binding count 1) becomes a plain
    /// value in the copy, unless it holds this very array.
    fn clone(&self) -> Self {
        let copy_value = |source_value: &PhpValue| -> PhpValue {
            if let PhpValue::Reference(php_reference) = source_value
                && php_reference.get_binding_count() == 1
            {
                let inner_value = php_reference.get_value();
                let is_self_array = matches!(
                    &inner_value,
                    PhpValue::Array(inner_array)
                        if std::ptr::eq(Rc::as_ptr(&inner_array.array_storage), self)
                );
                if !is_self_array {
                    return inner_value;
                }
            }
            source_value.clone()
        };
        let array_layout = match &self.array_layout {
            // Most arrays hold no reference: a plain copy of the elements
            // is much faster than checking each one in `copy_value`.
            ArrayLayout::PackedList(value_items) => {
                if value_items.iter().any(PhpValue::is_reference) {
                    ArrayLayout::PackedList(value_items.iter().map(copy_value).collect())
                } else {
                    ArrayLayout::PackedList(value_items.clone())
                }
            }
            ArrayLayout::HashedTable(hashed_table) => ArrayLayout::HashedTable(HashedTable {
                slot_items: if hashed_table
                    .slot_items
                    .iter()
                    .flatten()
                    .any(|hashed_entry| hashed_entry.entry_value.is_reference())
                {
                    hashed_table
                        .slot_items
                        .iter()
                        .map(|slot_item| {
                            slot_item.as_ref().map(|hashed_entry| HashedEntry {
                                entry_key: hashed_entry.entry_key.clone(),
                                entry_value: copy_value(&hashed_entry.entry_value),
                            })
                        })
                        .collect()
                } else {
                    hashed_table.slot_items.clone()
                },
                key_position_map: hashed_table.key_position_map.clone(),
                element_count: hashed_table.element_count,
            }),
        };
        Self {
            array_layout,
            next_free_index: self.next_free_index,
            pointer_position: self.pointer_position,
            // Loops walking the original continue on the copy.
            iterator_count: self.iterator_count,
            copied_from_id: if self.iterator_count > 0 {
                self as *const ArrayStorage as usize
            } else {
                0
            },
            // The copy is a new array, not in the root buffer.
            root_mark: RootMark::default(),
        }
    }
}

impl Drop for ArrayStorage {
    fn drop(&mut self) {
        if self.root_mark.is_buffered() {
            cycle_collector::remove_array_root(self);
        }
    }
}

impl ArrayStorage {
    /// Calls `value_visitor` with each element, in order (the cycle
    /// collector's walk).
    pub(crate) fn visit_element_values(&self, mut value_visitor: impl FnMut(&PhpValue)) {
        match &self.array_layout {
            ArrayLayout::PackedList(value_items) => value_items.iter().for_each(value_visitor),
            ArrayLayout::HashedTable(hashed_table) => {
                for hashed_entry in hashed_table.slot_items.iter().flatten() {
                    value_visitor(&hashed_entry.entry_value);
                }
            }
        }
    }
}

impl Drop for PhpArray {
    #[inline]
    fn drop(&mut self) {
        // A handle going away while others stay: the array may now be
        // garbage held only by a cycle (php-src's `gc_check_possible_root`).
        if Rc::strong_count(&self.array_storage) > 1 && self.array_storage.root_mark.is_unmarked() {
            cycle_collector::add_array_root(&self.array_storage);
        }
    }
}

impl PhpArray {
    /// See [`PhpValue::drop_engine_copy`].
    pub fn drop_engine_copy(self) {
        let engine_copy = std::mem::ManuallyDrop::new(self);
        // SAFETY: the handle is never used again (it is not dropped), so
        // the `Rc` moves out of it exactly once.
        let array_storage = unsafe { std::ptr::read(&engine_copy.array_storage) };
        drop(array_storage);
    }

    /// The shared storage, for the cycle collector.
    pub(crate) fn get_storage_rc(&self) -> &Rc<ArrayStorage> {
        &self.array_storage
    }

    /// Marks the array as never part of a cycle (php-src's immutable
    /// arrays: constants and literals), so the cycle collector never
    /// buffers it.
    pub fn mark_immutable(&self) {
        if self.array_storage.root_mark.is_unmarked() {
            self.array_storage.root_mark.mark_not_collectable();
        }
    }

    /// Marks the array as an object's property table: dropping a copy of
    /// it doesn't make it a possible root (php-src keeps declared
    /// properties in the object itself).
    pub(crate) fn mark_property_table(&self) {
        if self.array_storage.root_mark.is_unmarked() {
            self.array_storage.root_mark.mark_property_table();
        }
    }
}

impl HashedTable {
    /// Drops the empty slots once more than half of the slots are empty
    /// (like php-src's rehash), keeping the order and remapping the
    /// internal pointer.
    fn compact_if_sparse(&mut self, pointer_position: &mut usize) {
        let slot_count = self.slot_items.len();
        let empty_count = slot_count - self.element_count;
        if slot_count < COMPACTION_MIN_SLOT_COUNT || empty_count * 2 <= slot_count {
            return;
        }
        let old_slot_items = std::mem::take(&mut self.slot_items);
        let mut new_pointer_position = None;
        self.slot_items.reserve(self.element_count);
        for (old_position, slot_item) in old_slot_items.into_iter().enumerate() {
            if let Some(hashed_entry) = slot_item {
                if old_position >= *pointer_position && new_pointer_position.is_none() {
                    new_pointer_position = Some(self.slot_items.len());
                }
                self.slot_items.push(Some(hashed_entry));
            }
        }
        *pointer_position = new_pointer_position.unwrap_or(self.slot_items.len());
        self.key_position_map.clear();
        for (slot_position, slot_item) in self.slot_items.iter().enumerate() {
            if let Some(hashed_entry) = slot_item {
                self.key_position_map
                    .insert(hashed_entry.entry_key.clone(), slot_position);
            }
        }
    }
}

/// The iterator behind [`PhpArray::iterate_entry_items`].
enum EntryItemIterator<'array_life> {
    PackedList(std::iter::Enumerate<std::slice::Iter<'array_life, PhpValue>>),
    HashedTable(std::slice::Iter<'array_life, Option<HashedEntry>>),
}

impl<'array_life> Iterator for EntryItemIterator<'array_life> {
    type Item = (ArrayKey, &'array_life PhpValue);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            EntryItemIterator::PackedList(value_iterator) => {
                value_iterator.next().map(|(slot_position, slot_value)| {
                    (ArrayKey::Int(slot_position as i64), slot_value)
                })
            }
            EntryItemIterator::HashedTable(slot_iterator) => slot_iterator.find_map(|slot_item| {
                slot_item
                    .as_ref()
                    .map(|hashed_entry| (hashed_entry.entry_key.clone(), &hashed_entry.entry_value))
            }),
        }
    }
}

/// PHP's `ZEND_HANDLE_NUMERIC_STR` rule: an optional `-`, then digits with
/// no leading zero (except `"0"` itself), within the int range.
fn parse_canonical_integer(byte_slice: &[u8]) -> Option<i64> {
    let (is_negative, digit_slice) = match byte_slice.split_first() {
        Some((b'-', rest_slice)) => (true, rest_slice),
        _ => (false, byte_slice),
    };
    let first_digit = *digit_slice.first()?;
    if !digit_slice.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if first_digit == b'0' && byte_slice.len() > 1 {
        return None;
    }
    let mut magnitude_value: u64 = 0;
    for digit_byte in digit_slice {
        magnitude_value = magnitude_value
            .checked_mul(10)?
            .checked_add(u64::from(digit_byte - b'0'))?;
    }
    if is_negative {
        0i64.checked_sub_unsigned(magnitude_value)
    } else {
        i64::try_from(magnitude_value).ok()
    }
}

#[cfg(test)]
mod tests {
    //! Every expected result below was checked against `php8.5 -n`.

    use super::*;
    use crate::php_reference::PhpReference;

    fn make_int_key(int_key: i64) -> ArrayKey {
        ArrayKey::Int(int_key)
    }

    fn make_string_key(text_key: &str) -> ArrayKey {
        ArrayKey::String(PhpString::from(text_key))
    }

    fn collect_key_items(php_array: &PhpArray) -> Vec<ArrayKey> {
        php_array
            .iterate_entry_items()
            .map(|(entry_key, _)| entry_key)
            .collect()
    }

    fn get_int_value(php_value: &PhpValue) -> i64 {
        match php_value {
            PhpValue::Int(int_value) => *int_value,
            other_value => panic!("expected an int, got {other_value:?}"),
        }
    }

    /// `key($a) => current($a)` with int values, or None past the end.
    fn get_current_pair(php_array: &PhpArray) -> Option<(ArrayKey, i64)> {
        php_array
            .get_current_entry()
            .map(|(entry_key, entry_value)| (entry_key, get_int_value(entry_value)))
    }

    fn create_int_list(int_items: &[i64]) -> PhpArray {
        PhpArray::create_list(
            int_items
                .iter()
                .map(|int_value| PhpValue::Int(*int_value))
                .collect(),
        )
    }

    fn create_string_keyed(text_key_items: &[&str]) -> PhpArray {
        let mut php_array = PhpArray::create_empty();
        for (value_index, text_key) in text_key_items.iter().enumerate() {
            php_array.set_value(
                make_string_key(text_key),
                PhpValue::Int(value_index as i64 + 1),
            );
        }
        php_array
    }

    #[test]
    fn test_numeric_string_key() {
        let int_case_items: [(&str, i64); 5] = [
            ("0", 0),
            ("42", 42),
            ("-7", -7),
            ("9223372036854775807", i64::MAX),
            ("-9223372036854775808", i64::MIN),
        ];
        for (text_key, int_key) in int_case_items {
            assert_eq!(
                ArrayKey::from(text_key),
                make_int_key(int_key),
                "{text_key}"
            );
        }
        let string_case_items = [
            "042",
            "+1",
            "1.0",
            " 1",
            "-0",
            "9223372036854775808",
            "-9223372036854775809",
            "1 ",
            "",
            "-",
            "00",
            "0x1",
            "1e3",
            "99999999999999999999999",
        ];
        for text_key in string_case_items {
            assert_eq!(
                ArrayKey::from(text_key),
                make_string_key(text_key),
                "{text_key}"
            );
        }
    }

    #[test]
    fn test_list_operation() {
        let mut php_array = create_int_list(&[10, 20, 30]);
        assert!(php_array.is_packed_list());
        assert_eq!(php_array.get_length(), 3);
        assert!(!php_array.is_empty());
        assert_eq!(
            get_int_value(php_array.get_value(&make_int_key(1)).unwrap()),
            20
        );
        assert!(php_array.get_value(&make_int_key(3)).is_none());
        assert!(php_array.get_value(&make_int_key(-1)).is_none());
        assert!(!php_array.contains_key(&make_string_key("a")));
        assert_eq!(php_array.get_next_free_index(), 3);
        *php_array.get_value_mut(&make_int_key(0)).unwrap() = PhpValue::Int(11);
        assert_eq!(php_array.push_value(PhpValue::Int(40)), Ok(3));
        assert!(php_array.is_packed_list());
        assert_eq!(
            format!("{php_array:?}"),
            "{Int(0): Int(11), Int(1): Int(20), Int(2): Int(30), Int(3): Int(40)}"
        );

        let empty_array = PhpArray::default();
        assert!(empty_array.is_empty());
        assert!(empty_array.is_packed_list());
        assert_eq!(empty_array.get_next_free_index(), 0);
        assert!(empty_array.get_current_entry().is_none());
    }

    #[test]
    fn test_next_free_index() {
        // [-5 => 1, 2] has keys [-5, -4] since PHP 8.3.
        let mut php_array = PhpArray::create_empty();
        php_array.set_value(make_int_key(-5), PhpValue::Int(1));
        assert_eq!(php_array.push_value(PhpValue::Int(2)), Ok(-4));

        // [1,2,3]; unset($a[2]); $a[] = 4  =>  [0, 1, 3]
        let mut php_array = create_int_list(&[1, 2, 3]);
        php_array.remove_value(&make_int_key(2));
        assert!(php_array.is_packed_list());
        assert_eq!(php_array.push_value(PhpValue::Int(4)), Ok(3));
        assert_eq!(collect_key_items(&php_array), [0, 1, 3].map(make_int_key));
        assert!(!php_array.is_packed_list());

        // [5 => 1]; $a[-10] = 1; $a[] = 1  =>  [5, -10, 6]
        let mut php_array = PhpArray::create_empty();
        php_array.set_value(make_int_key(5), PhpValue::Int(1));
        php_array.set_value(make_int_key(-10), PhpValue::Int(1));
        php_array.push_value(PhpValue::Int(1)).unwrap();
        assert_eq!(collect_key_items(&php_array), [5, -10, 6].map(make_int_key));

        // [-3 => 1]; unset($a[-3]); $a[] = 1  =>  [-2]
        let mut php_array = PhpArray::create_empty();
        php_array.set_value(make_int_key(-3), PhpValue::Int(1));
        php_array.remove_value(&make_int_key(-3));
        php_array.push_value(PhpValue::Int(1)).unwrap();
        assert_eq!(collect_key_items(&php_array), [make_int_key(-2)]);

        // [3 => 1]; unset($a[3]); $a[] = 1  =>  [4]
        let mut php_array = PhpArray::create_empty();
        php_array.set_value(make_int_key(3), PhpValue::Int(1));
        php_array.remove_value(&make_int_key(3));
        assert_eq!(php_array.get_next_free_index(), 4);

        // ['a' => 1]; $a[] = 2  =>  ['a', 0]
        let mut php_array = create_string_keyed(&["a"]);
        php_array.push_value(PhpValue::Int(2)).unwrap();
        assert_eq!(
            collect_key_items(&php_array),
            [make_string_key("a"), make_int_key(0)]
        );

        // [PHP_INT_MIN => 1]; $a[] = 2  =>  [PHP_INT_MIN, PHP_INT_MIN + 1]
        let mut php_array = PhpArray::create_empty();
        php_array.set_value(make_int_key(i64::MIN), PhpValue::Int(1));
        assert_eq!(php_array.push_value(PhpValue::Int(2)), Ok(i64::MIN + 1));
    }

    #[test]
    fn test_push_beyond_int_max() {
        // [PHP_INT_MAX - 1 => 1]; $a[] = 2 works, a second $a[] throws
        // "Cannot add element to the array as the next element is already
        // occupied"; after unset($a[PHP_INT_MAX]) $a[] works again.
        let mut php_array = PhpArray::create_empty();
        php_array.set_value(make_int_key(i64::MAX - 1), PhpValue::Int(1));
        assert_eq!(php_array.push_value(PhpValue::Int(2)), Ok(i64::MAX));
        assert_eq!(php_array.push_value(PhpValue::Int(3)), Err(ArrayFullError));
        assert_eq!(php_array.get_length(), 2);
        php_array.remove_value(&make_int_key(i64::MAX));
        assert_eq!(php_array.push_value(PhpValue::Int(5)), Ok(i64::MAX));
        assert_eq!(
            collect_key_items(&php_array),
            [i64::MAX - 1, i64::MAX].map(make_int_key)
        );

        let mut php_array = PhpArray::create_empty();
        php_array.set_value(make_int_key(i64::MAX), PhpValue::Int(1));
        assert_eq!(php_array.push_value(PhpValue::Int(3)), Err(ArrayFullError));
    }

    #[test]
    fn test_order_after_unset_and_set() {
        // [1,2,3]; unset($a[1]); $a[1] = 9  =>  [0, 2, 1]
        let mut php_array = create_int_list(&[1, 2, 3]);
        assert_eq!(
            php_array
                .remove_value(&make_int_key(1))
                .map(|removed_value| get_int_value(&removed_value)),
            Some(2)
        );
        assert!(!php_array.is_packed_list());
        php_array.set_value(make_int_key(1), PhpValue::Int(9));
        assert_eq!(collect_key_items(&php_array), [0, 2, 1].map(make_int_key));
        assert_eq!(php_array.get_next_free_index(), 3);

        // ['x','y','z']; unset x; set x; set y  =>  [y, z, x]
        let mut php_array = create_string_keyed(&["x", "y", "z"]);
        php_array.remove_value(&make_string_key("x"));
        php_array.set_value(make_string_key("x"), PhpValue::Int(1));
        php_array.set_value(make_string_key("y"), PhpValue::Int(7));
        assert_eq!(
            collect_key_items(&php_array),
            ["y", "z", "x"].map(make_string_key)
        );
        assert_eq!(
            get_int_value(php_array.get_value(&make_string_key("y")).unwrap()),
            7
        );
        assert!(
            php_array
                .remove_value(&make_string_key("missing"))
                .is_none()
        );
        assert_eq!(php_array.get_length(), 3);
    }

    #[test]
    fn test_packed_to_hash_conversion() {
        let mut php_array = create_int_list(&[1, 2]);
        php_array.set_value(make_int_key(5), PhpValue::Int(3));
        assert!(!php_array.is_packed_list());
        assert_eq!(collect_key_items(&php_array), [0, 1, 5].map(make_int_key));
        assert_eq!(php_array.get_next_free_index(), 6);

        let mut php_array = create_int_list(&[1, 2]);
        php_array.set_value(make_string_key("a"), PhpValue::Int(3));
        assert!(!php_array.is_packed_list());

        let mut php_array = PhpArray::create_empty();
        php_array.set_value(make_int_key(1), PhpValue::Int(1));
        php_array.set_value(make_int_key(0), PhpValue::Int(0));
        assert!(!php_array.is_packed_list());
        assert_eq!(collect_key_items(&php_array), [1, 0].map(make_int_key));

        // Appending in order keeps the list form.
        let mut php_array = PhpArray::create_empty();
        for value_index in 0..5 {
            php_array.set_value(make_int_key(value_index), PhpValue::Int(value_index));
        }
        assert!(php_array.is_packed_list());
    }

    #[test]
    fn test_compaction_keeps_order_and_pointer() {
        let mut php_array = PhpArray::create_empty();
        for value_index in 0..100 {
            php_array.set_value(
                make_string_key(&format!("k{value_index}")),
                PhpValue::Int(value_index),
            );
        }
        php_array.move_pointer_to_end();
        for value_index in 0..90 {
            php_array.remove_value(&make_string_key(&format!("k{value_index}")));
        }
        php_array.set_value(make_string_key("new"), PhpValue::Int(1000));
        let expected_key_items: Vec<ArrayKey> = (90..100)
            .map(|value_index| make_string_key(&format!("k{value_index}")))
            .chain([make_string_key("new")])
            .collect();
        assert_eq!(collect_key_items(&php_array), expected_key_items);
        assert_eq!(
            get_current_pair(&php_array),
            Some((make_string_key("k99"), 99))
        );
        for value_index in 90..100 {
            let lookup_key = make_string_key(&format!("k{value_index}"));
            assert_eq!(
                get_int_value(php_array.get_value(&lookup_key).unwrap()),
                value_index
            );
        }
        assert_eq!(php_array.get_length(), 11);
    }

    #[test]
    fn test_copy_on_write() {
        let original_array = create_int_list(&[1, 2, 3]);
        let mut copied_array = original_array.clone();
        assert!(original_array.is_same_storage(&copied_array));
        assert!(copied_array.get_value(&make_int_key(0)).is_some());
        assert!(original_array.is_same_storage(&copied_array));
        copied_array.set_value(make_int_key(0), PhpValue::Int(100));
        assert!(!original_array.is_same_storage(&copied_array));
        assert_eq!(
            get_int_value(original_array.get_value(&make_int_key(0)).unwrap()),
            1
        );
        assert_eq!(
            get_int_value(copied_array.get_value(&make_int_key(0)).unwrap()),
            100
        );

        let original_array = create_string_keyed(&["a", "b"]);
        let mut copied_array = original_array.clone();
        copied_array.remove_value(&make_string_key("a"));
        assert_eq!(original_array.get_length(), 2);
        assert_eq!(copied_array.get_length(), 1);

        let original_array = create_string_keyed(&["a"]);
        let mut copied_array = original_array.clone();
        *copied_array.get_value_mut(&make_string_key("a")).unwrap() = PhpValue::Int(5);
        assert_eq!(
            get_int_value(original_array.get_value(&make_string_key("a")).unwrap()),
            1
        );

        // Missing keys don't force a copy.
        let original_array = create_int_list(&[1]);
        let mut copied_array = original_array.clone();
        assert!(copied_array.get_value_mut(&make_int_key(7)).is_none());
        assert!(copied_array.remove_value(&make_int_key(7)).is_none());
        assert!(original_array.is_same_storage(&copied_array));
    }

    #[test]
    fn test_reference_with_one_binding_dereferenced_on_copy() {
        // $x = 1; $a = [&$x]; unset($x); $b = $a; $b[0] = 2;  $a[0] is 1.
        let mut original_array = PhpArray::create_list(vec![PhpValue::Reference(
            PhpReference::create_reference(PhpValue::Int(1)),
        )]);
        let mut copied_array = original_array.clone();
        copied_array.set_value(make_string_key("other"), PhpValue::Null);
        assert!(
            !copied_array
                .get_value(&make_int_key(0))
                .unwrap()
                .is_reference()
        );
        assert!(
            original_array
                .get_value(&make_int_key(0))
                .unwrap()
                .is_reference()
        );
        copied_array.set_value(make_int_key(0), PhpValue::Int(2));
        let original_value = original_array.get_value(&make_int_key(0)).unwrap();
        assert_eq!(get_int_value(&original_value.resolve_reference()), 1);

        // $x = 1; $a = [&$x]; $b = $a; $b[0] = 2;  $a[0] and $x are 2.
        let shared_reference = PhpReference::create_reference(PhpValue::Int(1));
        original_array = PhpArray::create_list(vec![PhpValue::Reference(shared_reference.clone())]);
        let mut copied_array = original_array.clone();
        copied_array.push_value(PhpValue::Null).unwrap();
        let copied_element = copied_array.get_value_mut(&make_int_key(0)).unwrap();
        let PhpValue::Reference(copied_reference) = copied_element else {
            panic!("a reference bound elsewhere stays a reference");
        };
        copied_reference.set_value(PhpValue::Int(2));
        assert_eq!(get_int_value(&shared_reference.get_value()), 2);
        let original_value = original_array.get_value(&make_int_key(0)).unwrap();
        assert_eq!(get_int_value(&original_value.resolve_reference()), 2);

        // Hashed arrays too.
        let mut original_array = PhpArray::create_empty();
        original_array.set_value(
            make_string_key("r"),
            PhpValue::Reference(PhpReference::create_reference(PhpValue::Int(3))),
        );
        let mut copied_array = original_array.clone();
        copied_array.set_value(make_string_key("s"), PhpValue::Null);
        assert!(
            !copied_array
                .get_value(&make_string_key("r"))
                .unwrap()
                .is_reference()
        );
    }

    #[test]
    fn test_pointer_walk() {
        let mut php_array = create_int_list(&[1, 2, 3]);
        assert_eq!(get_current_pair(&php_array), Some((make_int_key(0), 1)));
        php_array.move_pointer_forward();
        php_array.move_pointer_forward();
        php_array.move_pointer_forward();
        assert_eq!(get_current_pair(&php_array), None);
        // prev() past the end stays past the end.
        php_array.move_pointer_backward();
        assert_eq!(get_current_pair(&php_array), None);
        php_array.reset_pointer();
        assert_eq!(get_current_pair(&php_array), Some((make_int_key(0), 1)));

        // end(); next(); $a[] = 4  =>  current is 3 => 4.
        let mut php_array = create_int_list(&[1, 2, 3]);
        php_array.move_pointer_to_end();
        assert_eq!(get_current_pair(&php_array), Some((make_int_key(2), 3)));
        php_array.move_pointer_forward();
        php_array.push_value(PhpValue::Int(4)).unwrap();
        assert_eq!(get_current_pair(&php_array), Some((make_int_key(3), 4)));

        // prev() from the first element goes past the end; $a[] = 4 then
        // becomes current.
        let mut php_array = create_int_list(&[1, 2, 3]);
        php_array.move_pointer_backward();
        assert_eq!(get_current_pair(&php_array), None);
        php_array.push_value(PhpValue::Int(4)).unwrap();
        assert_eq!(get_current_pair(&php_array), Some((make_int_key(3), 4)));

        // $a = []; $a[] = 1  =>  current is 0 => 1.
        let mut php_array = PhpArray::create_empty();
        php_array.push_value(PhpValue::Int(1)).unwrap();
        assert_eq!(get_current_pair(&php_array), Some((make_int_key(0), 1)));

        // prev() after deleting skips the removed element.
        let mut php_array = create_int_list(&[1, 2, 3]);
        php_array.move_pointer_forward();
        php_array.remove_value(&make_int_key(1));
        php_array.move_pointer_backward();
        assert_eq!(get_current_pair(&php_array), Some((make_int_key(0), 1)));
    }

    #[test]
    fn test_pointer_after_removing_current() {
        // [1,2,3]; next; unset($a[1])  =>  2 => 3
        let mut php_array = create_int_list(&[1, 2, 3]);
        php_array.move_pointer_forward();
        php_array.remove_value(&make_int_key(1));
        assert_eq!(get_current_pair(&php_array), Some((make_int_key(2), 3)));

        // [1,2,3]; end; unset($a[2])  =>  past end; $a[] = 4  =>  3 => 4
        let mut php_array = create_int_list(&[1, 2, 3]);
        php_array.move_pointer_to_end();
        php_array.remove_value(&make_int_key(2));
        assert_eq!(get_current_pair(&php_array), None);
        php_array.push_value(PhpValue::Int(4)).unwrap();
        assert_eq!(get_current_pair(&php_array), Some((make_int_key(3), 4)));

        // ['a','b','c']; next; unset b  =>  'c' => 3
        let mut php_array = create_string_keyed(&["a", "b", "c"]);
        php_array.move_pointer_forward();
        php_array.remove_value(&make_string_key("b"));
        assert_eq!(
            get_current_pair(&php_array),
            Some((make_string_key("c"), 3))
        );

        // ['a','b','c']; end; unset c  =>  past end; add d  =>  'd' => 4
        let mut php_array = create_string_keyed(&["a", "b", "c"]);
        php_array.move_pointer_to_end();
        php_array.remove_value(&make_string_key("c"));
        assert_eq!(get_current_pair(&php_array), None);
        php_array.set_value(make_string_key("d"), PhpValue::Int(4));
        assert_eq!(
            get_current_pair(&php_array),
            Some((make_string_key("d"), 4))
        );

        // ['a','b','c']; next; unset a  =>  'b' => 2
        let mut php_array = create_string_keyed(&["a", "b", "c"]);
        php_array.move_pointer_forward();
        php_array.remove_value(&make_string_key("a"));
        assert_eq!(
            get_current_pair(&php_array),
            Some((make_string_key("b"), 2))
        );

        // ['a','b','c']; next; unset b, c  =>  past end; add d  =>  'd' => 4
        let mut php_array = create_string_keyed(&["a", "b", "c"]);
        php_array.move_pointer_forward();
        php_array.remove_value(&make_string_key("b"));
        php_array.remove_value(&make_string_key("c"));
        assert_eq!(get_current_pair(&php_array), None);
        php_array.set_value(make_string_key("d"), PhpValue::Int(4));
        assert_eq!(
            get_current_pair(&php_array),
            Some((make_string_key("d"), 4))
        );

        // ['a','b','c']; end; next; unset b; add d  =>  'd' => 4
        let mut php_array = create_string_keyed(&["a", "b", "c"]);
        php_array.move_pointer_to_end();
        php_array.move_pointer_forward();
        php_array.remove_value(&make_string_key("b"));
        php_array.set_value(make_string_key("d"), PhpValue::Int(4));
        assert_eq!(
            get_current_pair(&php_array),
            Some((make_string_key("d"), 4))
        );

        // [1]; unset($a[0])  =>  past end; $a[] = 5  =>  1 => 5
        let mut php_array = create_int_list(&[1]);
        php_array.remove_value(&make_int_key(0));
        assert_eq!(get_current_pair(&php_array), None);
        php_array.push_value(PhpValue::Int(5)).unwrap();
        assert_eq!(get_current_pair(&php_array), Some((make_int_key(1), 5)));

        // [1,2,3]; unset($a[0])  =>  1 => 2
        let mut php_array = create_int_list(&[1, 2, 3]);
        php_array.remove_value(&make_int_key(0));
        assert_eq!(get_current_pair(&php_array), Some((make_int_key(1), 2)));
    }

    #[test]
    fn test_copy_keeps_pointer() {
        // $a = [1,2,3]; next($a); $b = $a; $b[] = 9  =>  both at 1 => 2
        let mut original_array = create_int_list(&[1, 2, 3]);
        original_array.move_pointer_forward();
        let mut copied_array = original_array.clone();
        copied_array.push_value(PhpValue::Int(9)).unwrap();
        assert_eq!(get_current_pair(&copied_array), Some((make_int_key(1), 2)));
        assert_eq!(
            get_current_pair(&original_array),
            Some((make_int_key(1), 2))
        );

        // $b = $a; next($b)  =>  $b at 2 => 3, $a still at 1 => 2
        let mut copied_array = original_array.clone();
        copied_array.move_pointer_forward();
        assert_eq!(get_current_pair(&copied_array), Some((make_int_key(2), 3)));
        assert_eq!(
            get_current_pair(&original_array),
            Some((make_int_key(1), 2))
        );
        assert!(!original_array.is_same_storage(&copied_array));
    }
}
