//! `SplObjectStorage`, ported from php-src's `ext/spl/spl_observer.c`: a
//! map from objects to data, in insertion order.
//!
//! Objects are keyed by their handle, or by `getHash()` when a subclass
//! overrides it. The storage keeps php-src's hash table layout: removed
//! entries leave holes that iteration skips, so a removal doesn't move
//! the iteration position.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use nphp_ext_api::nphp_runtime::php_object::ElementError;
use nphp_ext_api::{
    ArrayKey, NativeClass, NativeContext, NativeContextShortcut, NativeError, NativeHandler,
    NativeResult, ObjectHandle, ObjectPayload, PhpArray, PhpString, PhpValue,
};

use crate::{convert_property_table_keys, read_this_object};

mod multiple_iterator;

pub(crate) use multiple_iterator::{MULTIPLE_CLASS_ITEMS, MULTIPLE_METHOD_ITEMS};

pub(crate) const STORAGE_CLASS_ITEMS: &[NativeClass] = &[NativeClass {
    class_name: "SplObjectStorage",
    create_payload: Some(create_storage_payload),
}];

pub(crate) const STORAGE_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("SplObjectStorage", "attach", run_storage_attach),
    ("SplObjectStorage", "detach", run_storage_detach),
    ("SplObjectStorage", "contains", run_storage_contains),
    ("SplObjectStorage", "addAll", run_storage_add_all),
    ("SplObjectStorage", "removeAll", run_storage_remove_all),
    (
        "SplObjectStorage",
        "removeAllExcept",
        run_storage_remove_all_except,
    ),
    ("SplObjectStorage", "getInfo", run_storage_get_info),
    ("SplObjectStorage", "setInfo", run_storage_set_info),
    ("SplObjectStorage", "count", run_storage_count),
    ("SplObjectStorage", "rewind", run_storage_rewind),
    ("SplObjectStorage", "valid", run_storage_valid),
    ("SplObjectStorage", "key", run_storage_key),
    ("SplObjectStorage", "current", run_storage_current),
    ("SplObjectStorage", "next", run_storage_next),
    ("SplObjectStorage", "seek", run_storage_seek),
    ("SplObjectStorage", "serialize", run_storage_serialize),
    ("SplObjectStorage", "offsetExists", run_storage_contains),
    ("SplObjectStorage", "offsetGet", run_storage_offset_get),
    ("SplObjectStorage", "offsetSet", run_storage_attach),
    ("SplObjectStorage", "offsetUnset", run_storage_detach),
    ("SplObjectStorage", "getHash", run_storage_get_hash),
    (
        "SplObjectStorage",
        "__serialize",
        run_storage_magic_serialize,
    ),
    (
        "SplObjectStorage",
        "__unserialize",
        run_storage_magic_unserialize,
    ),
    ("SplObjectStorage", "__debugInfo", run_storage_debug_info),
];

/// How an object is found in the storage: its handle, or the string a
/// subclass's `getHash()` returned.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum StorageKey {
    Handle(u32),
    Hash(Vec<u8>),
}

#[derive(Clone)]
struct StorageEntry {
    entry_key: StorageKey,
    stored_object: ObjectHandle,
    entry_info: PhpValue,
}

#[derive(Clone, Default)]
struct StorageState {
    /// The entries in insertion order; a removed one leaves `None`.
    slot_items: Vec<Option<StorageEntry>>,
    slot_map: HashMap<StorageKey, usize>,
    /// The iteration position, a slot index (php-src's `HashPosition`).
    cursor_slot: usize,
    /// What `key()` returns.
    cursor_index: i64,
    /// `MultipleIterator`'s flags (php-src keeps them in the storage).
    iterator_flags: i64,
}

impl StorageState {
    fn count_entries(&self) -> usize {
        self.slot_map.len()
    }

    /// The first slot from `slot_index` that holds an entry.
    fn find_valid_slot(&self, mut slot_index: usize) -> usize {
        while slot_index < self.slot_items.len() && self.slot_items[slot_index].is_none() {
            slot_index += 1;
        }
        slot_index
    }

    fn read_cursor_entry(&self) -> Option<&StorageEntry> {
        self.slot_items
            .get(self.find_valid_slot(self.cursor_slot))?
            .as_ref()
    }

    fn rewind_cursor(&mut self) {
        self.cursor_slot = self.find_valid_slot(0);
        self.cursor_index = 0;
    }

    fn move_cursor_forward(&mut self) {
        let valid_slot = self.find_valid_slot(self.cursor_slot);
        self.cursor_slot = if valid_slot < self.slot_items.len() {
            self.find_valid_slot(valid_slot + 1)
        } else {
            self.slot_items.len()
        };
    }

    fn move_cursor_backward(&mut self) {
        let valid_slot = self.find_valid_slot(self.cursor_slot);
        if valid_slot >= self.slot_items.len() {
            return;
        }
        let mut slot_index = valid_slot;
        while slot_index > 0 {
            slot_index -= 1;
            if self.slot_items[slot_index].is_some() {
                self.cursor_slot = slot_index;
                return;
            }
        }
        self.cursor_slot = self.slot_items.len();
    }

    /// Adds an object or replaces its data; the old data is returned to
    /// be dropped after the storage is released.
    fn attach_entry(
        &mut self,
        entry_key: StorageKey,
        stored_object: ObjectHandle,
        entry_info: PhpValue,
    ) -> Option<PhpValue> {
        if let Some(&slot_index) = self.slot_map.get(&entry_key) {
            let existing_entry = self.slot_items[slot_index]
                .as_mut()
                .expect("a mapped slot holds an entry");
            return Some(std::mem::replace(
                &mut existing_entry.entry_info,
                entry_info,
            ));
        }
        self.slot_map
            .insert(entry_key.clone(), self.slot_items.len());
        self.slot_items.push(Some(StorageEntry {
            entry_key,
            stored_object,
            entry_info,
        }));
        None
    }

    /// Removes an object; the entry is returned to be dropped after the
    /// storage is released.
    fn detach_entry(&mut self, entry_key: &StorageKey) -> Option<StorageEntry> {
        let slot_index = self.slot_map.remove(entry_key)?;
        let removed_entry = self.slot_items[slot_index].take();
        self.compact_slots();
        removed_entry
    }

    /// Drops the holes once they are most of the slots, keeping the
    /// iteration position on the same entry.
    fn compact_slots(&mut self) {
        let slot_count = self.slot_items.len();
        if slot_count < 16 || self.slot_map.len() * 2 > slot_count {
            return;
        }
        let kept_before_cursor = self.slot_items[..self.cursor_slot.min(slot_count)]
            .iter()
            .filter(|slot_item| slot_item.is_some())
            .count();
        self.slot_items.retain(Option::is_some);
        self.slot_map.clear();
        for (slot_index, slot_item) in self.slot_items.iter().enumerate() {
            if let Some(storage_entry) = slot_item {
                self.slot_map
                    .insert(storage_entry.entry_key.clone(), slot_index);
            }
        }
        self.cursor_slot = kept_before_cursor;
    }

    fn collect_entries(&self) -> Vec<StorageEntry> {
        self.slot_items.iter().flatten().cloned().collect()
    }
}

/// The Rust data of a `SplObjectStorage` object.
struct StoragePayload {
    storage_state: RefCell<StorageState>,
    /// Whether the class uses its own `getHash()`, once known (php-src's
    /// `fptr_get_hash`, found when the object is made).
    uses_hash_method: Cell<Option<bool>>,
}

impl ObjectPayload for StoragePayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let mut storage_state = self.storage_state.borrow_mut();
        storage_state.slot_map.clear();
        let mut owned_items = Vec::new();
        for storage_entry in storage_state.slot_items.drain(..).flatten() {
            owned_items.push(PhpValue::Object(storage_entry.stored_object));
            owned_items.push(storage_entry.entry_info);
        }
        owned_items
    }

    /// The stored objects and their data (php-src's
    /// `spl_object_storage_get_gc`), so a storage that holds itself, or
    /// an object that holds the storage, is collected.
    fn visit_held_values(
        &self,
        value_visitor: &mut dyn FnMut(nphp_ext_api::nphp_runtime::php_object::HeldValue<'_>),
    ) -> bool {
        use nphp_ext_api::nphp_runtime::php_object::HeldValue;
        let Ok(storage_state) = self.storage_state.try_borrow() else {
            return false;
        };
        for storage_entry in storage_state.slot_items.iter().flatten() {
            value_visitor(HeldValue::Object(&storage_entry.stored_object));
            value_visitor(HeldValue::Value(&storage_entry.entry_info));
        }
        true
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    /// `unset($storage[$object])`: removes the object without rewinding,
    /// when objects are keyed by handle (no `getHash()` override).
    fn remove_element(&self, element_key: &PhpValue) -> Option<Result<(), ElementError>> {
        let PhpValue::Object(stored_object) = element_key else {
            return None;
        };
        if self.uses_hash_method.get() != Some(false) {
            return None;
        }
        let removed_entry = self
            .storage_state
            .borrow_mut()
            .detach_entry(&StorageKey::Handle(stored_object.get_object_id()));
        drop(removed_entry);
        Some(Ok(()))
    }

    /// Two storages are equal when they hold the same objects with equal
    /// data (php-src's `spl_object_storage_compare_objects()`).
    fn collect_compared_entries(&self) -> Option<PhpArray> {
        let mut compared_array = PhpArray::create_empty();
        for storage_entry in self.storage_state.borrow().collect_entries() {
            let entry_key = match storage_entry.entry_key {
                StorageKey::Handle(object_id) => ArrayKey::Int(i64::from(object_id)),
                StorageKey::Hash(hash_bytes) => {
                    ArrayKey::String(PhpString::from(hash_bytes.as_slice()))
                }
            };
            compared_array.set_value(entry_key, storage_entry.entry_info);
        }
        Some(compared_array)
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        let storage_state = self.storage_state.borrow();
        let mut cloned_state = StorageState::default();
        for storage_entry in storage_state.collect_entries() {
            cloned_state.attach_entry(
                storage_entry.entry_key,
                storage_entry.stored_object,
                storage_entry.entry_info,
            );
        }
        Some(Rc::new(StoragePayload {
            storage_state: RefCell::new(cloned_state),
            uses_hash_method: Cell::new(self.uses_hash_method.get()),
        }))
    }
}

fn create_storage_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(StoragePayload {
        storage_state: RefCell::new(StorageState::default()),
        uses_hash_method: Cell::new(None),
    })
}

fn read_storage_payload(
    object_handle: &ObjectHandle,
) -> Result<Rc<dyn ObjectPayload>, NativeError> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<StoragePayload>())
        .ok_or_else(|| {
            NativeError::create_throw(
                "Error",
                format!(
                    "{} object is not initialized",
                    object_handle.get_display_class_name()
                ),
            )
        })
}

/// Runs `storage_action` on an object's storage.
fn with_storage<ResultType>(
    storage_object: &ObjectHandle,
    storage_action: impl FnOnce(&mut StorageState) -> ResultType,
) -> Result<ResultType, NativeError> {
    let native_payload = read_storage_payload(storage_object)?;
    let storage_payload = native_payload
        .as_any()
        .downcast_ref::<StoragePayload>()
        .expect("read_storage_payload keeps only storage payloads");
    let mut storage_state = storage_payload.storage_state.borrow_mut();
    Ok(storage_action(&mut storage_state))
}

/// The key an object has in a storage: `getHash($object)` when the
/// storage's class overrides it, else the object's handle.
fn find_storage_key(
    native_context: &mut dyn NativeContext,
    storage_object: &ObjectHandle,
    stored_object: &ObjectHandle,
) -> Result<StorageKey, NativeError> {
    let native_payload = read_storage_payload(storage_object)?;
    let storage_payload = native_payload
        .as_any()
        .downcast_ref::<StoragePayload>()
        .expect("read_storage_payload keeps only storage payloads");
    let uses_hash_method = match storage_payload.uses_hash_method.get() {
        Some(uses_hash_method) => uses_hash_method,
        None => {
            let uses_hash_method = !native_context.is_internal_method(storage_object, "getHash");
            storage_payload.uses_hash_method.set(Some(uses_hash_method));
            uses_hash_method
        }
    };
    if !uses_hash_method {
        return Ok(StorageKey::Handle(stored_object.get_object_id()));
    }
    match native_context.call_method(
        storage_object,
        "getHash",
        vec![PhpValue::Object(stored_object.clone())],
    )? {
        PhpValue::String(hash_text) => Ok(StorageKey::Hash(hash_text.get_byte_slice().to_vec())),
        other_value => Err(NativeError::create_type_error(format!(
            "{}::getHash(): Return value must be of type string, {} returned",
            storage_object.get_display_class_name(),
            describe_value_name(&other_value)
        ))),
    }
}

/// php-src's `zend_zval_value_name()`: a class name for an object.
fn describe_value_name(php_value: &PhpValue) -> String {
    match php_value.resolve_reference() {
        PhpValue::Object(object_handle) => object_handle.get_display_class_name(),
        other_value => other_value.get_type_name().to_string(),
    }
}

/// An `object` parameter.
fn read_object_parameter(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> Result<ObjectHandle, NativeError> {
    match native_context
        .read_argument(parameter_index)
        .resolve_reference()
    {
        PhpValue::Object(object_handle) => Ok(object_handle),
        other_value => Err(native_context.create_argument_error(
            "TypeError",
            parameter_index + 1,
            parameter_name,
            &format!(
                "must be of type object, {} given",
                describe_value_name(&other_value)
            ),
        )),
    }
}

/// A `SplObjectStorage` parameter (`addAll()` and friends).
fn read_storage_parameter(
    native_context: &mut dyn NativeContext,
) -> Result<ObjectHandle, NativeError> {
    match native_context.read_argument(0).resolve_reference() {
        PhpValue::Object(object_handle) if read_storage_payload(&object_handle).is_ok() => {
            Ok(object_handle)
        }
        other_value => Err(native_context.create_argument_error(
            "TypeError",
            1,
            "storage",
            &format!(
                "must be of type SplObjectStorage, {} given",
                describe_value_name(&other_value)
            ),
        )),
    }
}

fn attach_object(
    native_context: &mut dyn NativeContext,
    storage_object: &ObjectHandle,
    stored_object: ObjectHandle,
    entry_info: PhpValue,
) -> Result<(), NativeError> {
    let entry_key = find_storage_key(native_context, storage_object, &stored_object)?;
    let replaced_info = with_storage(storage_object, |storage_state| {
        storage_state.attach_entry(entry_key, stored_object, entry_info)
    })?;
    drop(replaced_info);
    Ok(())
}

/// Removes an object; true when it was there.
fn detach_object(
    native_context: &mut dyn NativeContext,
    storage_object: &ObjectHandle,
    stored_object: &ObjectHandle,
) -> Result<bool, NativeError> {
    let entry_key = find_storage_key(native_context, storage_object, stored_object)?;
    let removed_entry = with_storage(storage_object, |storage_state| {
        storage_state.detach_entry(&entry_key)
    })?;
    Ok(removed_entry.is_some())
}

fn check_contains(
    native_context: &mut dyn NativeContext,
    storage_object: &ObjectHandle,
    stored_object: &ObjectHandle,
) -> Result<bool, NativeError> {
    let entry_key = find_storage_key(native_context, storage_object, stored_object)?;
    with_storage(storage_object, |storage_state| {
        storage_state.slot_map.contains_key(&entry_key)
    })
}

/// `attach($object, $info = null)` and `offsetSet()`.
fn run_storage_attach(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    let stored_object = read_object_parameter(native_context, 0, "object")?;
    let entry_info = native_context.read_argument(1).resolve_reference();
    attach_object(native_context, &storage_object, stored_object, entry_info)?;
    Ok(PhpValue::Null)
}

/// `detach($object)` and `offsetUnset()`: also rewinds.
fn run_storage_detach(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    let stored_object = read_object_parameter(native_context, 0, "object")?;
    detach_object(native_context, &storage_object, &stored_object)?;
    with_storage(&storage_object, StorageState::rewind_cursor)?;
    Ok(PhpValue::Null)
}

/// `contains($object)` and `offsetExists()`: true even when the data is
/// null.
fn run_storage_contains(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    let stored_object = read_object_parameter(native_context, 0, "object")?;
    Ok(PhpValue::Bool(check_contains(
        native_context,
        &storage_object,
        &stored_object,
    )?))
}

fn run_storage_offset_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    let stored_object = read_object_parameter(native_context, 0, "object")?;
    let entry_key = find_storage_key(native_context, &storage_object, &stored_object)?;
    with_storage(&storage_object, |storage_state| {
        let slot_index = *storage_state.slot_map.get(&entry_key)?;
        storage_state.slot_items[slot_index]
            .as_ref()
            .map(|storage_entry| storage_entry.entry_info.resolve_reference())
    })?
    .ok_or_else(|| NativeError::create_throw("UnexpectedValueException", "Object not found"))
}

/// `addAll($storage)`: the other storage's objects and data; the new
/// count.
fn run_storage_add_all(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    let other_object = read_storage_parameter(native_context)?;
    let other_entries = with_storage(&other_object, |storage_state| {
        storage_state.collect_entries()
    })?;
    for storage_entry in other_entries {
        attach_object(
            native_context,
            &storage_object,
            storage_entry.stored_object,
            storage_entry.entry_info,
        )?;
    }
    with_storage(&storage_object, |storage_state| {
        storage_state.cursor_index = 0;
        PhpValue::Int(storage_state.count_entries() as i64)
    })
}

/// `removeAll($storage)`: removes the other storage's objects; the new
/// count.
fn run_storage_remove_all(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    let other_object = read_storage_parameter(native_context)?;
    let other_entries = with_storage(&other_object, |storage_state| {
        storage_state.collect_entries()
    })?;
    for storage_entry in other_entries {
        detach_object(
            native_context,
            &storage_object,
            &storage_entry.stored_object,
        )?;
    }
    with_storage(&storage_object, |storage_state| {
        storage_state.rewind_cursor();
        PhpValue::Int(storage_state.count_entries() as i64)
    })
}

/// `removeAllExcept($storage)`: keeps only the other storage's objects;
/// the new count.
fn run_storage_remove_all_except(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    let other_object = read_storage_parameter(native_context)?;
    let own_entries = with_storage(&storage_object, |storage_state| {
        storage_state.collect_entries()
    })?;
    for storage_entry in own_entries {
        if !check_contains(native_context, &other_object, &storage_entry.stored_object)? {
            detach_object(
                native_context,
                &storage_object,
                &storage_entry.stored_object,
            )?;
        }
    }
    with_storage(&storage_object, |storage_state| {
        storage_state.rewind_cursor();
        PhpValue::Int(storage_state.count_entries() as i64)
    })
}

/// `getInfo()`: the current object's data.
fn run_storage_get_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    with_storage(&storage_object, |storage_state| {
        storage_state
            .read_cursor_entry()
            .map_or(PhpValue::Null, |storage_entry| {
                storage_entry.entry_info.clone()
            })
    })
}

/// `setInfo($info)`: replaces the current object's data.
fn run_storage_set_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    let new_info = native_context.read_argument(0).resolve_reference();
    let old_info = with_storage(&storage_object, |storage_state| {
        let valid_slot = storage_state.find_valid_slot(storage_state.cursor_slot);
        storage_state
            .slot_items
            .get_mut(valid_slot)?
            .as_mut()
            .map(|storage_entry| std::mem::replace(&mut storage_entry.entry_info, new_info))
    })?;
    drop(old_info);
    Ok(PhpValue::Null)
}

/// `count($mode = COUNT_NORMAL)`: the number of objects.
fn run_storage_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    Ok(PhpValue::Int(with_storage(
        &storage_object,
        |storage_state| storage_state.count_entries() as i64,
    )?))
}

fn run_storage_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    with_storage(&storage_object, StorageState::rewind_cursor)?;
    Ok(PhpValue::Null)
}

fn run_storage_valid(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    Ok(PhpValue::Bool(with_storage(
        &storage_object,
        |storage_state| storage_state.read_cursor_entry().is_some(),
    )?))
}

fn run_storage_key(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    Ok(PhpValue::Int(with_storage(
        &storage_object,
        |storage_state| storage_state.cursor_index,
    )?))
}

/// `current()`: the current object.
fn run_storage_current(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    with_storage(&storage_object, |storage_state| {
        storage_state
            .read_cursor_entry()
            .map(|storage_entry| PhpValue::Object(storage_entry.stored_object.clone()))
    })?
    .ok_or_else(|| {
        NativeError::create_throw("RuntimeException", "Called current() on invalid iterator")
    })
}

fn run_storage_next(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    with_storage(&storage_object, |storage_state| {
        storage_state.move_cursor_forward();
        storage_state.cursor_index += 1;
    })?;
    Ok(PhpValue::Null)
}

/// `seek($offset)`, walking as php-src does.
fn run_storage_seek(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    let seek_position = native_context.read_int_argument(0);
    with_storage(&storage_object, |storage_state| {
        if seek_position < 0 || seek_position >= storage_state.count_entries() as i64 {
            return Err(NativeError::create_throw(
                "OutOfBoundsException",
                format!("Seek position {seek_position} is out of range"),
            ));
        }
        if seek_position == 0 {
            storage_state.rewind_cursor();
        } else if seek_position > storage_state.cursor_index {
            while seek_position > storage_state.cursor_index {
                storage_state.move_cursor_forward();
                storage_state.cursor_index += 1;
            }
        } else if seek_position < storage_state.cursor_index {
            if storage_state.cursor_index - seek_position > seek_position {
                storage_state.rewind_cursor();
                while seek_position > storage_state.cursor_index {
                    storage_state.move_cursor_forward();
                    storage_state.cursor_index += 1;
                }
            } else {
                while seek_position < storage_state.cursor_index {
                    storage_state.move_cursor_backward();
                    storage_state.cursor_index -= 1;
                }
            }
        }
        Ok(PhpValue::Null)
    })?
}

/// `getHash($object)`: `spl_object_hash($object)`.
fn run_storage_get_hash(native_context: &mut dyn NativeContext) -> NativeResult {
    let stored_object = read_object_parameter(native_context, 0, "object")?;
    let object_id = stored_object.get_object_id();
    Ok(PhpValue::from(
        format!("{object_id:016x}0000000000000000").as_str(),
    ))
}

/// `serialize()` (the `Serializable` form): `x:i:<count>;` then
/// `<object>,<data>;` for each, then `m:<properties>`.
fn run_storage_serialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    let storage_entries = with_storage(&storage_object, |storage_state| {
        storage_state.collect_entries()
    })?;
    let serialize_function = PhpValue::from("serialize");
    let serialize_value = |native_context: &mut dyn NativeContext, php_value: PhpValue| {
        native_context
            .call_value(&serialize_function, vec![php_value])
            .map(|serialized_value| match serialized_value {
                PhpValue::String(serialized_text) => serialized_text.get_byte_slice().to_vec(),
                _ => Vec::new(),
            })
    };
    let mut serialized_bytes = format!("x:i:{};", storage_entries.len()).into_bytes();
    for storage_entry in storage_entries {
        serialized_bytes.extend(serialize_value(
            native_context,
            PhpValue::Object(storage_entry.stored_object),
        )?);
        serialized_bytes.push(b',');
        serialized_bytes.extend(serialize_value(native_context, storage_entry.entry_info)?);
        serialized_bytes.push(b';');
    }
    serialized_bytes.extend_from_slice(b"m:");
    serialized_bytes.extend(serialize_value(
        native_context,
        PhpValue::Array(storage_object.get_property_table()),
    )?);
    Ok(PhpValue::String(PhpString::from(
        serialized_bytes.as_slice(),
    )))
}

/// `__serialize()`: `[[object, data, object, data, ...], properties]`.
fn run_storage_magic_serialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    let mut storage_array = PhpArray::create_empty();
    for storage_entry in with_storage(&storage_object, |storage_state| {
        storage_state.collect_entries()
    })? {
        let _ = storage_array.push_value(PhpValue::Object(storage_entry.stored_object));
        let _ = storage_array.push_value(storage_entry.entry_info);
    }
    let mut serialized_array = PhpArray::create_empty();
    let _ = serialized_array.push_value(PhpValue::Array(storage_array));
    let _ = serialized_array.push_value(PhpValue::Array(convert_property_table_keys(
        &storage_object.get_property_table(),
    )));
    Ok(PhpValue::Array(serialized_array))
}

/// `__unserialize($data)`.
fn run_storage_magic_unserialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    let serialized_array = native_context.read_array_argument(0);
    let read_entry = |entry_index: i64| {
        serialized_array
            .get_value(&ArrayKey::Int(entry_index))
            .map(PhpValue::resolve_reference)
    };
    let (Some(PhpValue::Array(storage_array)), Some(PhpValue::Array(member_array))) =
        (read_entry(0), read_entry(1))
    else {
        return Err(NativeError::create_throw(
            "UnexpectedValueException",
            "Incomplete or ill-typed serialization data",
        ));
    };
    if storage_array.get_length() % 2 != 0 {
        return Err(NativeError::create_throw(
            "UnexpectedValueException",
            "Odd number of elements",
        ));
    }
    let mut pending_key = None;
    for (_, entry_value) in storage_array.iterate_entry_items() {
        let entry_value = entry_value.resolve_reference();
        match pending_key.take() {
            None => pending_key = Some(entry_value),
            Some(PhpValue::Object(stored_object)) => {
                attach_object(native_context, &storage_object, stored_object, entry_value)?;
            }
            Some(_) => {
                return Err(NativeError::create_throw(
                    "UnexpectedValueException",
                    "Non-object key",
                ));
            }
        }
    }
    native_context.load_object_properties(&storage_object, &member_array)?;
    Ok(PhpValue::Null)
}

/// `__debugInfo()`: the properties, then the private `storage` as
/// `[['obj' => ..., 'inf' => ...], ...]`.
fn run_storage_debug_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let storage_object = read_this_object(native_context)?;
    let mut debug_array = storage_object.get_property_table();
    let mut storage_array = PhpArray::create_empty();
    for storage_entry in with_storage(&storage_object, |storage_state| {
        storage_state.collect_entries()
    })? {
        let mut entry_array = PhpArray::create_empty();
        entry_array.set_value(
            ArrayKey::String(PhpString::from("obj")),
            PhpValue::Object(storage_entry.stored_object),
        );
        entry_array.set_value(
            ArrayKey::String(PhpString::from("inf")),
            storage_entry.entry_info,
        );
        let _ = storage_array.push_value(PhpValue::Array(entry_array));
    }
    debug_array.set_value(
        ArrayKey::String(PhpString::from("\0SplObjectStorage\0storage")),
        PhpValue::Array(storage_array),
    );
    Ok(PhpValue::Array(debug_array))
}
