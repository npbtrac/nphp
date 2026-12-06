//! `WeakReference` and `WeakMap`, ported from php-src's
//! `Zend/zend_weakrefs.c`.
//!
//! Both hold their objects through weak handles, which don't keep the
//! objects alive. php-src removes an object's `WeakMap` entries the moment
//! the object is freed; nphp drops the entries of freed objects the next
//! time the map is used, so `count()`, iteration and `var_dump()` never
//! show them (only the moment a value of such an entry is released can
//! differ).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use nphp_ext_api::nphp_runtime::RuntimeDiagnostic;
use nphp_ext_api::nphp_runtime::php_object::{ElementError, WeakObjectHandle};
use nphp_ext_api::{
    ArrayKey, IterationCursor, NativeClass, NativeContext, NativeError, NativeResult, ObjectHandle,
    ObjectPayload, PhpArray, PhpString, PhpValue, create_internal_iterator,
};

pub(crate) const WEAK_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: "WeakReference",
        create_payload: None,
    },
    NativeClass {
        class_name: "WeakMap",
        create_payload: Some(create_weak_map_payload),
    },
];

thread_local! {
    /// The live `WeakReference` of each object, by the object's id: as in
    /// php-src, `WeakReference::create()` gives the same one back while it
    /// is alive.
    static WEAK_REFERENCE_MAP: RefCell<HashMap<u32, (WeakObjectHandle, WeakObjectHandle)>> =
        RefCell::new(HashMap::new());
}

/// A `WeakReference`'s object.
struct WeakReferencePayload {
    referent_handle: WeakObjectHandle,
}

impl ObjectPayload for WeakReferencePayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn is_uncloneable(&self) -> bool {
        true
    }

    /// php-src's `get_debug_info`: `["object"]`, the object or null.
    fn collect_added_property_items(&self) -> Vec<(ArrayKey, PhpValue)> {
        let referent_value = self
            .referent_handle
            .upgrade_handle()
            .map_or(PhpValue::Null, PhpValue::Object);
        vec![(ArrayKey::String(PhpString::from("object")), referent_value)]
    }
}

/// `new WeakReference()` is not allowed.
pub(crate) fn run_weak_reference_construct(
    _native_context: &mut dyn NativeContext,
) -> NativeResult {
    Err(NativeError::create_throw(
        "Error",
        "Direct instantiation of WeakReference is not allowed, use WeakReference::create instead",
    ))
}

/// `WeakReference::create(object $object)`.
pub(crate) fn run_weak_reference_create(native_context: &mut dyn NativeContext) -> NativeResult {
    let PhpValue::Object(referent_object) = native_context.read_argument(0).resolve_reference()
    else {
        return Err(NativeError::create_type_error(
            "WeakReference::create(): Argument #1 ($object) must be of type object",
        ));
    };
    let referent_id = referent_object.get_object_id();
    let existing_reference = WEAK_REFERENCE_MAP.with(|reference_map| {
        let reference_map = reference_map.borrow();
        let (referent_handle, reference_handle) = reference_map.get(&referent_id)?;
        if !referent_handle.is_handle_of(&referent_object) {
            return None;
        }
        reference_handle.upgrade_handle()
    });
    if let Some(reference_object) = existing_reference {
        return Ok(PhpValue::Object(reference_object));
    }
    let reference_object = native_context.create_bare_object("WeakReference")?;
    reference_object.set_native_payload(Rc::new(WeakReferencePayload {
        referent_handle: referent_object.downgrade_handle(),
    }));
    WEAK_REFERENCE_MAP.with(|reference_map| {
        let mut reference_map = reference_map.borrow_mut();
        reference_map.retain(|_, (referent_handle, reference_handle)| {
            referent_handle.is_alive() && reference_handle.is_alive()
        });
        reference_map.insert(
            referent_id,
            (
                referent_object.downgrade_handle(),
                reference_object.downgrade_handle(),
            ),
        );
    });
    Ok(PhpValue::Object(reference_object))
}

/// `WeakReference::get()`: the object, or null once it is gone.
pub(crate) fn run_weak_reference_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let referent_object = native_context
        .get_this_object()
        .and_then(|this_object| this_object.get_native_payload())
        .and_then(|native_payload| {
            native_payload
                .as_any()
                .downcast_ref::<WeakReferencePayload>()
                .and_then(|reference_payload| reference_payload.referent_handle.upgrade_handle())
        });
    Ok(referent_object.map_or(PhpValue::Null, PhpValue::Object))
}

/// One `WeakMap` entry.
#[derive(Clone)]
struct WeakMapEntry {
    key_handle: WeakObjectHandle,
    entry_value: PhpValue,
}

/// A `WeakMap`'s entries, in insertion order: a removed entry leaves a
/// hole, so a removal doesn't move an iteration position.
#[derive(Clone, Default)]
struct WeakMapState {
    slot_items: Vec<Option<WeakMapEntry>>,
    /// Object id to slot index.
    slot_map: HashMap<u32, usize>,
}

impl WeakMapState {
    /// The slot of `key_object`'s entry. An entry of a freed object whose
    /// id is now `key_object`'s is removed.
    fn find_slot(&mut self, key_object: &ObjectHandle) -> Option<usize> {
        let object_id = key_object.get_object_id();
        let slot_index = *self.slot_map.get(&object_id)?;
        let is_same_object = self.slot_items[slot_index]
            .as_ref()
            .is_some_and(|map_entry| map_entry.key_handle.is_handle_of(key_object));
        if is_same_object {
            return Some(slot_index);
        }
        self.slot_map.remove(&object_id);
        self.slot_items[slot_index] = None;
        None
    }

    /// Removes the entries of objects that are gone.
    fn remove_dead_entries(&mut self) -> Vec<PhpValue> {
        let mut released_value_items = Vec::new();
        for slot_entry in &mut self.slot_items {
            if slot_entry
                .as_ref()
                .is_some_and(|map_entry| !map_entry.key_handle.is_alive())
            {
                let map_entry = slot_entry.take().expect("checked above");
                released_value_items.push(map_entry.entry_value);
            }
        }
        let slot_item_slice = &self.slot_items;
        self.slot_map
            .retain(|_, slot_index| slot_item_slice[*slot_index].is_some());
        // Trailing holes can go: no position points past the live ones.
        while matches!(self.slot_items.last(), Some(None)) {
            self.slot_items.pop();
        }
        released_value_items
    }

    fn collect_live_entries(&self) -> Vec<(ObjectHandle, PhpValue)> {
        self.slot_items
            .iter()
            .flatten()
            .filter_map(|map_entry| {
                Some((
                    map_entry.key_handle.upgrade_handle()?,
                    map_entry.entry_value.clone(),
                ))
            })
            .collect()
    }
}

struct WeakMapPayload {
    map_state: RefCell<WeakMapState>,
}

impl ObjectPayload for WeakMapPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let taken_state = std::mem::take(&mut *self.map_state.borrow_mut());
        taken_state
            .slot_items
            .into_iter()
            .flatten()
            .map(|map_entry| map_entry.entry_value)
            .collect()
    }

    /// The values (the keys are weak), as php-src's `zend_weakmap_get_gc`
    /// lists them, so a map whose value holds the map is collected.
    fn visit_held_values(
        &self,
        value_visitor: &mut dyn FnMut(nphp_ext_api::nphp_runtime::php_object::HeldValue<'_>),
    ) -> bool {
        use nphp_ext_api::nphp_runtime::php_object::HeldValue;
        let Ok(map_state) = self.map_state.try_borrow() else {
            return false;
        };
        for map_entry in map_state.slot_items.iter().flatten() {
            value_visitor(HeldValue::Value(&map_entry.entry_value));
        }
        true
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        Some(Rc::new(WeakMapPayload {
            map_state: RefCell::new(self.map_state.borrow().clone()),
        }))
    }

    /// php-src's `get_properties_for` (debug): a list of `key`/`value`
    /// pairs.
    fn collect_shown_element_items(&self) -> Vec<(ArrayKey, PhpValue)> {
        let live_entry_items = self.map_state.borrow().collect_live_entries();
        live_entry_items
            .into_iter()
            .enumerate()
            .map(|(entry_index, (key_object, entry_value))| {
                let mut pair_array = PhpArray::create_empty();
                pair_array.set_value(
                    ArrayKey::String(PhpString::from("key")),
                    PhpValue::Object(key_object),
                );
                pair_array.set_value(ArrayKey::String(PhpString::from("value")), entry_value);
                (
                    ArrayKey::Int(entry_index as i64),
                    PhpValue::Array(pair_array),
                )
            })
            .collect()
    }

    /// `$map[$object][] = ...` changes the entry in place (php-src's
    /// `read_dimension` for writing).
    fn update_element(
        &self,
        element_key: Option<&PhpValue>,
        _diagnostic_items: &mut Vec<RuntimeDiagnostic>,
        element_update: &mut dyn FnMut(&mut PhpValue),
    ) -> Option<Result<(), ElementError>> {
        let key_object = match read_element_key(element_key) {
            Ok(key_object) => key_object,
            Err(element_error) => return Some(Err(element_error)),
        };
        let mut map_state = self.map_state.borrow_mut();
        let Some(slot_index) = map_state.find_slot(&key_object) else {
            // `offsetSet()` adds it; reading it first (`$map[$o][] = 1`) fails.
            return None;
        };
        let map_entry = map_state.slot_items[slot_index]
            .as_mut()
            .expect("find_slot gives a slot with an entry");
        element_update(&mut map_entry.entry_value);
        Some(Ok(()))
    }

    /// `isset($map[$object])`, `$map[$object] ?? ...`: no error for a
    /// missing object.
    fn read_element(
        &self,
        element_key: &PhpValue,
        _diagnostic_items: &mut Vec<RuntimeDiagnostic>,
    ) -> Option<Result<Option<PhpValue>, ElementError>> {
        let key_object = match read_element_key(Some(element_key)) {
            Ok(key_object) => key_object,
            Err(element_error) => return Some(Err(element_error)),
        };
        let mut map_state = self.map_state.borrow_mut();
        let entry_value = map_state.find_slot(&key_object).map(|slot_index| {
            map_state.slot_items[slot_index]
                .as_ref()
                .expect("find_slot gives a slot with an entry")
                .entry_value
                .clone()
        });
        Some(Ok(entry_value))
    }

    fn create_iteration_payload(
        &self,
        object_handle: &ObjectHandle,
    ) -> Option<Rc<dyn ObjectPayload>> {
        Some(nphp_ext_api::InternalIteratorPayload::create_payload(
            Box::new(WeakMapCursor {
                map_object: object_handle.clone(),
                cursor_slot: 0,
            }),
        ))
    }
}

fn create_weak_map_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(WeakMapPayload {
        map_state: RefCell::new(WeakMapState::default()),
    })
}

/// The object a key must be: `[]` and other values are errors.
fn read_element_key(element_key: Option<&PhpValue>) -> Result<ObjectHandle, ElementError> {
    match element_key.map(PhpValue::resolve_reference) {
        None => Err(ElementError {
            class_name: "Error",
            error_message: "Cannot append to WeakMap".to_string(),
        }),
        Some(PhpValue::Object(key_object)) => Ok(key_object),
        Some(_) => Err(ElementError {
            class_name: "TypeError",
            error_message: "WeakMap key must be an object".to_string(),
        }),
    }
}

fn create_missing_error(key_object: &ObjectHandle) -> ElementError {
    ElementError {
        class_name: "Error",
        error_message: format!(
            "Object {}#{} not contained in WeakMap",
            key_object.get_display_class_name(),
            key_object.get_object_id()
        ),
    }
}

fn convert_element_error(element_error: ElementError) -> NativeError {
    NativeError::create_throw(element_error.class_name, element_error.error_message)
}

/// Runs `map_update` on `$this`'s entries. Values it releases are dropped
/// after the entries are unlocked, since a destructor may use the map.
fn update_this_map<ResultType>(
    native_context: &mut dyn NativeContext,
    map_update: impl FnOnce(&mut WeakMapState, &mut Vec<PhpValue>) -> ResultType,
) -> Result<ResultType, NativeError> {
    let map_object = native_context.get_this_object().ok_or_else(|| {
        NativeError::create_throw("Error", "Using $this when not in object context")
    })?;
    let native_payload = map_object
        .get_native_payload()
        .ok_or_else(|| NativeError::create_throw("Error", "The WeakMap is not initialized"))?;
    let map_payload = native_payload
        .as_any()
        .downcast_ref::<WeakMapPayload>()
        .ok_or_else(|| NativeError::create_throw("Error", "The WeakMap is not initialized"))?;
    let mut released_value_items = Vec::new();
    let update_result = {
        let mut map_state = map_payload.map_state.borrow_mut();
        released_value_items.extend(map_state.remove_dead_entries());
        map_update(&mut map_state, &mut released_value_items)
    };
    drop(released_value_items);
    Ok(update_result)
}

fn read_key_argument(native_context: &mut dyn NativeContext) -> Result<ObjectHandle, NativeError> {
    let key_value = native_context.read_argument(0);
    read_element_key(Some(&key_value)).map_err(convert_element_error)
}

/// `offsetGet($object)`.
pub(crate) fn run_weak_map_offset_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let key_object = read_key_argument(native_context)?;
    update_this_map(native_context, |map_state, _| {
        let slot_index = map_state.find_slot(&key_object)?;
        map_state.slot_items[slot_index]
            .as_ref()
            .map(|map_entry| map_entry.entry_value.resolve_reference())
    })?
    .ok_or_else(|| convert_element_error(create_missing_error(&key_object)))
}

/// `offsetSet($object, $value)`.
pub(crate) fn run_weak_map_offset_set(native_context: &mut dyn NativeContext) -> NativeResult {
    let key_object = read_key_argument(native_context)?;
    let new_value = native_context.read_argument(1).resolve_reference();
    update_this_map(
        native_context,
        |map_state, released_value_items| match map_state.find_slot(&key_object) {
            Some(slot_index) => {
                let map_entry = map_state.slot_items[slot_index]
                    .as_mut()
                    .expect("find_slot gives a slot with an entry");
                released_value_items.push(std::mem::replace(&mut map_entry.entry_value, new_value));
            }
            None => {
                map_state
                    .slot_map
                    .insert(key_object.get_object_id(), map_state.slot_items.len());
                map_state.slot_items.push(Some(WeakMapEntry {
                    key_handle: key_object.downgrade_handle(),
                    entry_value: new_value,
                }));
            }
        },
    )?;
    Ok(PhpValue::Null)
}

/// `offsetExists($object)`: true when the object has a non-null value.
pub(crate) fn run_weak_map_offset_exists(native_context: &mut dyn NativeContext) -> NativeResult {
    let key_object = read_key_argument(native_context)?;
    let is_set = update_this_map(native_context, |map_state, _| {
        map_state.find_slot(&key_object).is_some_and(|slot_index| {
            map_state.slot_items[slot_index]
                .as_ref()
                .is_some_and(|map_entry| {
                    !matches!(map_entry.entry_value.resolve_reference(), PhpValue::Null)
                })
        })
    })?;
    Ok(PhpValue::Bool(is_set))
}

/// `offsetUnset($object)`.
pub(crate) fn run_weak_map_offset_unset(native_context: &mut dyn NativeContext) -> NativeResult {
    let key_object = read_key_argument(native_context)?;
    update_this_map(native_context, |map_state, released_value_items| {
        if let Some(slot_index) = map_state.find_slot(&key_object) {
            map_state.slot_map.remove(&key_object.get_object_id());
            if let Some(map_entry) = map_state.slot_items[slot_index].take() {
                released_value_items.push(map_entry.entry_value);
            }
        }
    })?;
    Ok(PhpValue::Null)
}

/// `count()`.
pub(crate) fn run_weak_map_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_count = update_this_map(native_context, |map_state, _| map_state.slot_map.len())?;
    Ok(PhpValue::Int(entry_count as i64))
}

/// `getIterator()`: an `InternalIterator` over the entries.
pub(crate) fn run_weak_map_get_iterator(native_context: &mut dyn NativeContext) -> NativeResult {
    let map_object = native_context.get_this_object().ok_or_else(|| {
        NativeError::create_throw("Error", "Using $this when not in object context")
    })?;
    update_this_map(native_context, |_, _| ())?;
    let iterator_object = create_internal_iterator(
        native_context,
        Box::new(WeakMapCursor {
            map_object,
            cursor_slot: 0,
        }),
    )?;
    Ok(PhpValue::Object(iterator_object))
}

/// Iterates a `WeakMap` by slot: keys are the objects.
struct WeakMapCursor {
    map_object: ObjectHandle,
    cursor_slot: usize,
}

impl WeakMapCursor {
    /// The live entry at or after the cursor, moving the cursor to it.
    fn find_cursor_entry(&mut self) -> Option<(ObjectHandle, PhpValue)> {
        let native_payload = self.map_object.get_native_payload()?;
        let map_payload = native_payload.as_any().downcast_ref::<WeakMapPayload>()?;
        let map_state = map_payload.map_state.borrow();
        while self.cursor_slot < map_state.slot_items.len() {
            if let Some(map_entry) = &map_state.slot_items[self.cursor_slot]
                && let Some(key_object) = map_entry.key_handle.upgrade_handle()
            {
                return Some((key_object, map_entry.entry_value.clone()));
            }
            self.cursor_slot += 1;
        }
        None
    }
}

impl IterationCursor for WeakMapCursor {
    fn rewind_cursor(
        &mut self,
        _native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        self.cursor_slot = 0;
        Ok(())
    }

    fn is_cursor_valid(
        &mut self,
        _native_context: &mut dyn NativeContext,
    ) -> Result<bool, NativeError> {
        Ok(self.find_cursor_entry().is_some())
    }

    fn read_cursor_value(&mut self, _native_context: &mut dyn NativeContext) -> NativeResult {
        Ok(self
            .find_cursor_entry()
            .map(|(_, entry_value)| entry_value.resolve_reference())
            .unwrap_or_default())
    }

    fn read_cursor_key(&mut self, _native_context: &mut dyn NativeContext) -> NativeResult {
        Ok(self
            .find_cursor_entry()
            .map_or(PhpValue::Null, |(key_object, _)| {
                PhpValue::Object(key_object)
            }))
    }

    fn move_cursor_forward(
        &mut self,
        _native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        if self.find_cursor_entry().is_some() {
            self.cursor_slot += 1;
        }
        Ok(())
    }
}
