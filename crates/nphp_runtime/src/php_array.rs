//! PHP arrays: ordered hash maps with copy-on-write.
//!
//! INTERFACE ONLY: the implementation is being written (see Epic 3).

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
        let _ = string_key;
        todo!()
    }
}

/// Returned when `$array[] = ...` can't pick a key because the next one
/// would be beyond `PHP_INT_MAX`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArrayFullError;

/// A PHP array. Cloning is cheap: clones share storage until one of them is
/// changed, and that one then gets its own copy (copy-on-write).
#[derive(Debug, Clone, Default)]
pub struct PhpArray {}

impl PhpArray {
    pub fn create_empty() -> Self {
        todo!()
    }

    /// Builds a list `[0 => a, 1 => b, ...]`.
    pub fn create_list(value_items: Vec<PhpValue>) -> Self {
        let _ = value_items;
        todo!()
    }

    /// The number of elements (`count()`).
    pub fn get_length(&self) -> usize {
        todo!()
    }

    pub fn is_empty(&self) -> bool {
        todo!()
    }

    pub fn get_value(&self, array_key: &ArrayKey) -> Option<&PhpValue> {
        let _ = array_key;
        todo!()
    }

    /// Mutable access to an element, copying shared storage first.
    pub fn get_value_mut(&mut self, array_key: &ArrayKey) -> Option<&mut PhpValue> {
        let _ = array_key;
        todo!()
    }

    pub fn contains_key(&self, array_key: &ArrayKey) -> bool {
        let _ = array_key;
        todo!()
    }

    /// `$array[$key] = $value`: replaces in place (keeping the position) or
    /// appends at the end.
    pub fn set_value(&mut self, array_key: ArrayKey, new_value: PhpValue) {
        let _ = (array_key, new_value);
        todo!()
    }

    /// `$array[] = $value`, using the next free int key.
    pub fn push_value(&mut self, new_value: PhpValue) -> Result<i64, ArrayFullError> {
        let _ = new_value;
        todo!()
    }

    /// `unset($array[$key])`; returns the removed value.
    pub fn remove_value(&mut self, array_key: &ArrayKey) -> Option<PhpValue> {
        let _ = array_key;
        todo!()
    }

    /// The key `$array[] = ...` would use next.
    pub fn get_next_free_index(&self) -> i64 {
        todo!()
    }

    /// Every element in order.
    pub fn iterate_entry_items(&self) -> impl Iterator<Item = (ArrayKey, &PhpValue)> + '_ {
        todo!();
        #[allow(unreachable_code)]
        std::iter::empty()
    }

    /// Whether both arrays share the same storage.
    pub fn is_same_storage(&self, other_array: &PhpArray) -> bool {
        let _ = other_array;
        todo!()
    }

    /// Whether the array is stored in the compact list form.
    pub fn is_packed_list(&self) -> bool {
        todo!()
    }

    /// The internal pointer (`current()`, `key()`, `next()`, `prev()`,
    /// `reset()`, `end()`): the element it points at, if any.
    pub fn get_current_entry(&self) -> Option<(ArrayKey, &PhpValue)> {
        todo!()
    }

    pub fn move_pointer_forward(&mut self) {
        todo!()
    }

    pub fn move_pointer_backward(&mut self) {
        todo!()
    }

    pub fn reset_pointer(&mut self) {
        todo!()
    }

    pub fn move_pointer_to_end(&mut self) {
        todo!()
    }
}
