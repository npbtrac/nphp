//! PHP objects: handles to shared, reference-counted storage.
//!
//! An object lives in an `Rc`; every [`ObjectHandle`] is one strong count.
//! Like PHP's `zend_objects_store`, each live object owns a numeric id
//! (`spl_object_id()`): ids start at 1, and a freed id is reused before a
//! new one is taken, the most recently freed first.
//!
//! When the last handle of an object whose class has `__destruct` goes
//! away, the object is not freed: it is kept alive in a pending queue (see
//! [`take_pending_destructor_items`]) so the engine can run the destructor.
//! A destructor runs at most once, so when the engine drops the object
//! again it is freed, even if the destructor stored `$this` somewhere in
//! the meantime (the object then lives on until that copy goes away).
//!
//! Freeing an object releases its properties through an explicit work
//! list instead of recursion, so a chain of 100,000 objects each holding
//! the next is freed without overflowing the stack. The work list also
//! keeps PHP's id order: the ids of objects freed while freeing an object
//! are released before that object's own id, in property order.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fmt;
use std::rc::{Rc, Weak};

use crate::RuntimeDiagnostic;
use crate::cycle_collector::{self, RootMark};
use crate::php_array::{ArrayKey, PhpArray};
use crate::php_string::PhpString;
use crate::php_value::PhpValue;

/// Data the engine attaches to a built-in kind of object (see
/// [`ObjectHandle::set_native_payload`]).
pub trait ObjectPayload: std::any::Any {
    /// The PHP values the payload holds, taken out (left empty), so a
    /// cycle through them can be broken when the request ends.
    fn take_owned_values(&self) -> Vec<PhpValue>;

    fn as_any(&self) -> &dyn std::any::Any;

    /// Calls `value_visitor` with every PHP value the payload holds, for
    /// the cycle collector (php-src's `get_gc` handler), and returns true;
    /// false when it can't (the default), and then nothing the payload
    /// holds is collected as part of a cycle.
    fn visit_held_values(&self, _value_visitor: &mut dyn FnMut(HeldValue<'_>)) -> bool {
        false
    }

    /// The data of a `clone` of the object; `None` when the clone starts
    /// with fresh data.
    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        None
    }

    /// Why the object can't be cloned (the message of the `Error`
    /// `clone` throws), or `None` when it can.
    fn describe_clone_error(&self) -> Option<String> {
        None
    }

    /// Why `new` refuses the class (php-src's `get_constructor` handler
    /// throwing an `Error`: "Cannot directly construct InflateContext, use
    /// inflate_init() instead"), or `None` when it may be made with `new`.
    fn describe_construct_error(&self) -> Option<String> {
        None
    }

    /// The class of the exception [`Self::describe_construct_error`]
    /// throws (`Error`; `PDORow`'s is a `PDOException`).
    fn get_construct_error_class(&self) -> &'static str {
        "Error"
    }

    /// Whether the class has no `clone` handler (php-src's `clone_obj`
    /// set to `NULL`), so `clone` throws "Trying to clone an uncloneable
    /// object of class C" with the object's class.
    fn is_uncloneable(&self) -> bool {
        false
    }

    /// Whether `(int)` of the object is its id, without a warning
    /// (php-src's `cast_object` handler of curl's handles, which keeps
    /// `(int) $handle` working as it did for a resource).
    fn is_int_cast_to_id(&self) -> bool {
        false
    }

    /// The object as a scalar (php-src's `cast_object` handler for
    /// `_IS_BOOL`, `IS_LONG`, `IS_DOUBLE`, `_IS_NUMBER` and `IS_STRING`):
    /// what `if`, `(int)`, `(float)`, arithmetic and comparison with a
    /// scalar use (`(string)` calls `__toString()`);
    /// `None` for the standard behavior (true, or 1 with a warning).
    /// SimpleXML's elements are their text this way. Runs no PHP code.
    fn cast_payload_scalar(&self, _cast_kind: ScalarCastKind) -> Option<PhpValue> {
        None
    }

    /// The object that gets a call to a method the class doesn't have
    /// (php-src's `get_method` handler of `IteratorIterator` and
    /// `RecursiveIteratorIterator`, which call the inner iterator's
    /// method); `None` for "Call to undefined method".
    fn find_forwarded_object(&self) -> Option<ObjectHandle> {
        None
    }

    /// The methods the object has besides its class's (php-src's
    /// `get_method` handler of PDO, which looks in the connected driver's
    /// `pdo_hash_methods()` table after the class's own methods and
    /// `__call()`): an `nphp_ext_api::ExtensionModule` whose stub declares
    /// them as methods of the object's built-in class, or `None`.
    fn get_driver_method_module(&self) -> Option<&'static (dyn std::any::Any + Send + Sync)> {
        None
    }

    /// Elements an internal class shows before its properties in
    /// `var_dump()`, `print_r()`, `var_export()` and `(array)` (php-src's
    /// `get_properties` handler): `SplFixedArray`'s `[0] => ...`.
    fn collect_shown_element_items(&self) -> Vec<(ArrayKey, PhpValue)> {
        Vec::new()
    }

    /// Entries an internal class adds to its properties in `var_dump()`,
    /// `print_r()`, `var_export()`, `(array)` and `json_encode()`
    /// (php-src's `get_properties_for` handler, which updates a copy of the
    /// properties): each replaces the property of its name, or comes after
    /// them. `DateTime` shows `date`, `timezone_type` and `timezone`.
    fn collect_added_property_items(&self) -> Vec<(ArrayKey, PhpValue)> {
        Vec::new()
    }

    /// The value of a property the object doesn't have, for an internal
    /// class whose `read_property` handler computes some properties
    /// (`DateInterval` made from a string keeps `y`, `d`, ... out of its
    /// properties but still reads them); `None` for "Undefined property".
    /// Also answers `isset()`.
    fn read_missing_property(&self, _property_name: &PhpString) -> Option<PhpValue> {
        None
    }

    /// True when `$o->p` for a property the object doesn't have works on
    /// the element `$o['p']` instead (`ArrayObject::ARRAY_AS_PROPS`, as
    /// php-src's `spl_array_read_property` and its siblings do).
    fn has_element_properties(&self) -> bool {
        false
    }

    /// The property handlers of an internal class that computes some of
    /// its properties with the engine's help (php-src's `read_property`,
    /// `write_property`, `has_property`, `unset_property` and
    /// `get_debug_info` handlers of DOM): an
    /// `nphp_ext_api::NativePropertyHandler`, or `None`.
    fn get_property_handler(&self) -> Option<&'static (dyn std::any::Any + Send + Sync)> {
        None
    }

    /// The message of the `Error` PHP code gets when it writes, modifies
    /// (`is_unset` false) or unsets a property an internal class's
    /// handlers keep to themselves (`DatePeriod`'s "Cannot modify readonly
    /// property DatePeriod::$start"); `None` to go on as usual.
    /// `class_name` is the object's class.
    fn describe_property_write_error(
        &self,
        _property_name: &PhpString,
        _is_unset: bool,
        _class_name: &str,
    ) -> Option<String> {
        None
    }

    /// The class of the exception [`Self::describe_property_write_error`]
    /// throws (`Error`; Reflection's is a `ReflectionException`).
    fn get_write_error_class(&self) -> &'static str {
        "Error"
    }

    /// For an internal class that keeps its elements itself
    /// (`SplFixedArray`): runs `element_update` on the element at
    /// `element_key` in place, as php-src's `read_dimension` handlers
    /// give a pointer for writing (`$fa[0][] = 1` changes the element);
    /// `None` for a key of `[]`. Returns `None` when the class has no
    /// such elements, or the class's error.
    fn update_element(
        &self,
        _element_key: Option<&PhpValue>,
        _diagnostic_items: &mut Vec<RuntimeDiagnostic>,
        _element_update: &mut dyn FnMut(&mut PhpValue),
    ) -> Option<Result<(), ElementError>> {
        None
    }

    /// Whether the class has its own `get_properties` handler, so an
    /// `ArrayObject` can't use its properties as storage ("Overloaded
    /// object of type C is not compatible with ArrayObject").
    fn has_properties_handler(&self) -> bool {
        false
    }

    /// `isset($o[$key])`, `empty($o[$key])` and `$o[$key] ?? $d` on an
    /// internal class with its own `has_dimension`/`read_dimension`
    /// handlers (`ArrayObject`): the element's value, `Some(None)` when it
    /// is missing; `None` to call `offsetExists()` and `offsetGet()`.
    fn read_element(
        &self,
        _element_key: &PhpValue,
        _diagnostic_items: &mut Vec<RuntimeDiagnostic>,
    ) -> Option<Result<Option<PhpValue>, ElementError>> {
        None
    }

    /// `unset($o[$key])` on an internal class with its own
    /// `unset_dimension` handler (`SplObjectStorage` removes the object
    /// without rewinding, unlike its `offsetUnset()`); `None` to call
    /// `offsetUnset()`.
    fn remove_element(&self, _element_key: &PhpValue) -> Option<Result<(), ElementError>> {
        None
    }

    /// php-src's `compare` handler of an internal class that compares
    /// its objects itself, also with objects of other classes that share
    /// the handler (`DateTime` with `DateTimeImmutable`, by their time):
    /// -1, 0 or 1 against `other_payload` (1 when they can't be compared),
    /// or `None` to compare the objects as usual. Runs before the classes
    /// are checked.
    fn compare_payload(
        &self,
        _other_payload: &dyn ObjectPayload,
        _diagnostic_items: &mut Vec<RuntimeDiagnostic>,
    ) -> Option<i32> {
        None
    }

    /// What `==` compares instead of the properties, for an internal
    /// class compared by its contents (php-src's `compare` handler):
    /// `SplObjectStorage` gives each object's data by handle. Both objects
    /// must give one.
    fn collect_compared_entries(&self) -> Option<PhpArray> {
        None
    }

    /// The data of a separate iterator for `foreach` and the other ways
    /// of iterating the object (php-src's `get_iterator` handler), which
    /// the engine puts in an `InternalIterator` object; `None` when they
    /// call the object's own `Iterator` methods.
    fn create_iteration_payload(
        &self,
        _object_handle: &ObjectHandle,
    ) -> Option<Rc<dyn ObjectPayload>> {
        None
    }
}

/// A handle the engine holds for a moment while it works on an object
/// (php-src works on it in place): dropped with
/// [`ObjectHandle::drop_engine_copy`], so it doesn't make the object a
/// possible root of the cycle collector.
pub struct EngineObjectCopy {
    object_handle: Option<ObjectHandle>,
}

impl EngineObjectCopy {
    pub fn create_copy(object_handle: ObjectHandle) -> Self {
        Self {
            object_handle: Some(object_handle),
        }
    }
}

impl std::ops::Deref for EngineObjectCopy {
    type Target = ObjectHandle;

    fn deref(&self) -> &ObjectHandle {
        self.object_handle
            .as_ref()
            .expect("the handle is taken only when the copy goes")
    }
}

impl Drop for EngineObjectCopy {
    fn drop(&mut self) {
        if let Some(object_handle) = self.object_handle.take() {
            object_handle.drop_engine_copy();
        }
    }
}

/// A value an object's payload holds (see
/// [`ObjectPayload::visit_held_values`]).
pub enum HeldValue<'held> {
    Value(&'held PhpValue),
    Object(&'held ObjectHandle),
    Array(&'held PhpArray),
}

/// The scalar type an object is cast to (see
/// [`ObjectPayload::cast_payload_scalar`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalarCastKind {
    Bool,
    Int,
    Float,
    /// An int or a float, for arithmetic (php-src's `_IS_NUMBER`).
    Number,
    /// A string, where the engine can't call `__toString()` (`.=` on what
    /// a class's `get_property_ptr_ptr` gave).
    String,
}

/// The object's payload cast to a scalar, if its class casts itself
/// ([`ObjectPayload::cast_payload_scalar`]).
pub fn cast_object_scalar(
    object_handle: &ObjectHandle,
    cast_kind: ScalarCastKind,
) -> Option<PhpValue> {
    object_handle
        .get_native_payload()?
        .cast_payload_scalar(cast_kind)
}

/// An error from an internal class's element access: the exception's
/// class and message.
#[derive(Debug, Clone)]
pub struct ElementError {
    pub class_name: &'static str,
    pub error_message: String,
}

/// How a lazy object is initialized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LazyKind {
    /// The initializer fills the object itself.
    LazyGhost,
    /// The factory returns the instance the object then forwards to.
    LazyProxy,
}

/// A lazy object's state (php-src's `zend_lazy_object_info`).
#[derive(Clone)]
pub enum LazyState {
    /// Not initialized: the properties are lazy until it is.
    Uninitialized {
        lazy_kind: LazyKind,
        /// The initializer (a ghost) or factory (a proxy).
        initializer_value: PhpValue,
        /// `ReflectionClass::SKIP_*` options.
        option_bits: i64,
        /// The table keys of the properties that are still lazy.
        lazy_key_items: Vec<PhpString>,
    },
    /// An initialized proxy, and the instance it forwards to.
    InitializedProxy(ObjectHandle),
}

/// A handle to an object. `$b = $a` clones the handle: both see the same
/// object. When the last handle goes away, the object's destructor is
/// queued (see [`take_pending_destructor_items`]) and its memory freed.
pub struct ObjectHandle {
    object_storage: Rc<ObjectStorage>,
}

impl ObjectHandle {
    /// Creates an object of class `class_name` with no properties. Its id
    /// (`spl_object_id()`, the `#3` in `var_dump`) is the lowest free one,
    /// as in PHP. `has_destructor` says whether the class has
    /// `__destruct`.
    pub fn create_object(class_name: PhpString, has_destructor: bool) -> Self {
        OBJECT_STORE.with(|object_store| {
            let mut store_guard = object_store.borrow_mut();
            let object_id = store_guard.reserve_object_id();
            let object_storage = Rc::new(ObjectStorage {
                object_id,
                class_name,
                class_slot: Cell::new(u32::MAX),
                root_mark: RootMark::default(),
                is_id_released: Cell::new(false),
                object_state: RefCell::new(ObjectState {
                    property_table: None,
                    has_destructor,
                    is_destructed: false,
                    is_uncomparable: false,
                    native_payload: None,
                    lazy_state: None,
                    #[cfg(test)]
                    attached_value: PhpValue::Null,
                }),
            });
            store_guard.slot_items[(object_id - 1) as usize] = Some(Rc::downgrade(&object_storage));
            Self { object_storage }
        })
    }

    pub fn get_object_id(&self) -> u32 {
        self.object_storage.object_id
    }

    pub fn get_class_name(&self) -> PhpString {
        self.object_storage.class_name.clone()
    }

    /// The class name, without counting a reference to it.
    pub fn borrow_class_name(&self) -> &PhpString {
        &self.object_storage.class_name
    }

    /// The number the engine noted for the object's class with
    /// [`Self::note_class_slot`] (its own index of declared classes), or
    /// `u32::MAX` when it noted none. A cache: the engine checks it still
    /// names the object's class before using it.
    pub fn read_class_slot(&self) -> u32 {
        self.object_storage.class_slot.get()
    }

    /// Notes the engine's number for the object's class (see
    /// [`Self::read_class_slot`]).
    pub fn note_class_slot(&self, class_slot: u32) {
        self.object_storage.class_slot.set(class_slot);
    }

    /// The class name as messages show it: an anonymous class's name
    /// stops at its NUL byte (`class@anonymous`), as in PHP.
    pub fn get_display_class_name(&self) -> String {
        let name_bytes = self.object_storage.class_name.get_byte_slice();
        let display_end = name_bytes
            .iter()
            .position(|name_byte| *name_byte == 0)
            .unwrap_or(name_bytes.len());
        String::from_utf8_lossy(&name_bytes[..display_end]).into_owned()
    }

    /// Attaches the engine's data for a built-in kind of object.
    pub fn set_native_payload(&self, native_payload: Rc<dyn ObjectPayload>) {
        let old_payload = self
            .object_storage
            .object_state
            .borrow_mut()
            .native_payload
            .replace(native_payload);
        drop(old_payload);
    }

    pub fn get_native_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        self.object_storage
            .object_state
            .borrow()
            .native_payload
            .clone()
    }

    /// Makes the object compare equal only to itself, and uncomparable to
    /// anything else (enum cases).
    pub fn mark_uncomparable(&self) {
        self.object_storage
            .object_state
            .borrow_mut()
            .is_uncomparable = true;
    }

    pub fn is_uncomparable(&self) -> bool {
        self.object_storage.object_state.borrow().is_uncomparable
    }

    /// Whether both handles are the same object (`===`).
    pub fn is_same_object(&self, other_handle: &ObjectHandle) -> bool {
        Rc::ptr_eq(&self.object_storage, &other_handle.object_storage)
    }

    /// Whether the object is lazy: not initialized yet, or a proxy.
    pub fn is_lazy(&self) -> bool {
        self.object_storage
            .object_state
            .borrow()
            .lazy_state
            .is_some()
    }

    pub fn get_lazy_state(&self) -> Option<LazyState> {
        self.object_storage.object_state.borrow().lazy_state.clone()
    }

    /// Sets (or, with `None`, clears) the lazy state. The old state is
    /// dropped after the borrow ends: dropping it may free other objects.
    pub fn set_lazy_state(&self, lazy_state: Option<LazyState>) -> Option<LazyState> {
        std::mem::replace(
            &mut self.object_storage.object_state.borrow_mut().lazy_state,
            lazy_state,
        )
    }

    /// Marks a property (by table key) as no longer lazy: it then reads
    /// and writes without initializing the object.
    pub fn remove_lazy_key(&self, property_key: &PhpString) {
        if let Some(LazyState::Uninitialized { lazy_key_items, .. }) =
            &mut self.object_storage.object_state.borrow_mut().lazy_state
        {
            lazy_key_items.retain(|lazy_key| lazy_key != property_key);
        }
    }

    /// Changes the keys of the still-lazy properties of an uninitialized
    /// lazy object (nothing for another object).
    pub fn update_lazy_keys(&self, update_callback: impl FnOnce(&mut Vec<PhpString>)) {
        if let Some(LazyState::Uninitialized { lazy_key_items, .. }) =
            &mut self.object_storage.object_state.borrow_mut().lazy_state
        {
            update_callback(lazy_key_items);
        }
    }

    /// Whether a property (by table key) of an uninitialized lazy object
    /// is still lazy.
    pub fn is_lazy_key(&self, property_key: &PhpString) -> bool {
        matches!(
            &self.object_storage.object_state.borrow().lazy_state,
            Some(LazyState::Uninitialized { lazy_key_items, .. })
                if lazy_key_items.contains(property_key)
        )
    }

    pub fn read_property(&self, property_name: &PhpString) -> Option<PhpValue> {
        let state_guard = self.object_storage.object_state.borrow();
        let property_table = state_guard.property_table.as_ref()?;
        property_table
            .get_value(&ArrayKey::String(property_name.clone()))
            .cloned()
    }

    pub fn write_property(&self, property_name: PhpString, new_value: PhpValue) {
        // The old value is dropped after the borrow ends: dropping it may
        // free other objects.
        let old_value = self.update_property_table(|property_table| {
            let property_key = ArrayKey::String(property_name);
            match property_table.get_value_mut(&property_key) {
                Some(stored_value) => Some(std::mem::replace(stored_value, new_value)),
                None => {
                    property_table.set_value(property_key, new_value);
                    None
                }
            }
        });
        drop(old_value);
    }

    pub fn remove_property(&self, property_name: &PhpString) -> Option<PhpValue> {
        let mut state_guard = self.object_storage.object_state.borrow_mut();
        let property_table = state_guard.property_table.as_mut()?;
        property_table.remove_value(&ArrayKey::String(property_name.clone()))
    }

    /// A snapshot of the properties in order (cheap: copy-on-write).
    /// The properties `var_dump()`, `print_r()`, `var_export()` and
    /// `(array)` show: the payload's elements
    /// ([`ObjectPayload::collect_shown_element_items`]), then the property
    /// table, updated with the payload's added entries
    /// ([`ObjectPayload::collect_added_property_items`]).
    pub fn get_shown_property_table(&self) -> PhpArray {
        let Some(native_payload) = self.get_native_payload() else {
            return self.get_property_table();
        };
        let element_items = native_payload.collect_shown_element_items();
        let added_items = native_payload.collect_added_property_items();
        if element_items.is_empty() && added_items.is_empty() {
            return self.get_property_table();
        }
        let mut shown_table = PhpArray::create_empty();
        for (element_key, element_value) in element_items {
            shown_table.set_value(element_key, element_value);
        }
        for (property_key, property_value) in self.get_property_table().iterate_entry_items() {
            shown_table.set_value(property_key, property_value.clone());
        }
        for (added_key, added_value) in added_items {
            shown_table.set_value(added_key, added_value);
        }
        shown_table
    }

    pub fn get_property_table(&self) -> PhpArray {
        match &self.object_storage.object_state.borrow().property_table {
            Some(property_table) => {
                property_table.mark_property_table();
                property_table.clone()
            }
            None => PhpArray::create_empty(),
        }
    }

    /// Changes the property table in place.
    pub fn update_property_table<R>(&self, update_callback: impl FnOnce(&mut PhpArray) -> R) -> R {
        let mut state_guard = self.object_storage.object_state.borrow_mut();
        let property_table = state_guard
            .property_table
            .get_or_insert_with(PhpArray::create_empty);
        let update_result = update_callback(property_table);
        property_table.mark_property_table();
        update_result
    }

    /// Marks the destructor as run, so it never runs twice.
    pub fn mark_destructed(&self) {
        self.object_storage.object_state.borrow_mut().is_destructed = true;
    }

    /// Whether the class has `__destruct` and it has not run (nor been
    /// queued) yet. At the end of a request the engine calls the
    /// destructor only of the live objects for which this is true.
    pub fn has_pending_destructor(&self) -> bool {
        let state_guard = self.object_storage.object_state.borrow();
        state_guard.has_destructor && !state_guard.is_destructed
    }

    /// How many handles share this object (PHP's refcount).
    pub fn get_handle_count(&self) -> usize {
        Rc::strong_count(&self.object_storage)
    }

    /// Takes the property table out (leaving none), for breaking cycles
    /// when the request ends.
    pub(crate) fn take_owned_content(&self) -> Vec<PhpValue> {
        let mut state_guard = self.object_storage.object_state.borrow_mut();
        state_guard.take_owned_content()
    }

    #[cfg(test)]
    pub(crate) fn set_attached_value(&self, attached_value: PhpValue) {
        let old_value = std::mem::replace(
            &mut self.object_storage.object_state.borrow_mut().attached_value,
            attached_value,
        );
        drop(old_value);
    }
}

impl ObjectHandle {
    /// See [`PhpValue::drop_engine_copy`]. The last handle goes as usual
    /// (the destructor is queued).
    pub fn drop_engine_copy(self) {
        if Rc::strong_count(&self.object_storage) == 1 {
            drop(self);
            return;
        }
        let engine_copy = std::mem::ManuallyDrop::new(self);
        // SAFETY: the handle is never used again (it is not dropped), so
        // the `Rc` moves out of it exactly once; it isn't the last one.
        let object_storage = unsafe { std::ptr::read(&engine_copy.object_storage) };
        drop(object_storage);
    }

    /// The shared storage, for the cycle collector.
    pub(crate) fn get_storage_rc(&self) -> &Rc<ObjectStorage> {
        &self.object_storage
    }

    pub(crate) fn create_from_storage(object_storage: Rc<ObjectStorage>) -> Self {
        Self { object_storage }
    }

    /// A handle that doesn't keep the object alive (`WeakReference`,
    /// `WeakMap`).
    pub fn downgrade_handle(&self) -> WeakObjectHandle {
        WeakObjectHandle {
            object_storage: Rc::downgrade(&self.object_storage),
        }
    }
}

/// A handle to an object that doesn't keep it alive: it gives the object
/// back while something else holds it.
#[derive(Clone)]
pub struct WeakObjectHandle {
    object_storage: Weak<ObjectStorage>,
}

impl WeakObjectHandle {
    /// The object, while it is alive.
    pub fn upgrade_handle(&self) -> Option<ObjectHandle> {
        self.object_storage
            .upgrade()
            .map(|object_storage| ObjectHandle { object_storage })
    }

    /// Whether this is a weak handle of `object_handle`'s object (even
    /// after the object is gone, no other object matches).
    pub fn is_handle_of(&self, object_handle: &ObjectHandle) -> bool {
        std::ptr::eq(
            self.object_storage.as_ptr(),
            Rc::as_ptr(&object_handle.object_storage),
        )
    }

    pub fn is_alive(&self) -> bool {
        self.object_storage.strong_count() > 0
    }
}

impl Clone for ObjectHandle {
    fn clone(&self) -> Self {
        Self {
            object_storage: Rc::clone(&self.object_storage),
        }
    }
}

impl Drop for ObjectHandle {
    fn drop(&mut self) {
        if Rc::strong_count(&self.object_storage) != 1 {
            // Other handles stay: the object may now be garbage held only
            // by a cycle (php-src's `gc_check_possible_root`).
            if self.object_storage.root_mark.is_unmarked() {
                cycle_collector::add_object_root(&self.object_storage);
            }
            return;
        }
        // This is the last handle. If the destructor still has to run, keep
        // the object alive in the pending queue instead of freeing it.
        let should_queue = match self.object_storage.object_state.try_borrow_mut() {
            Ok(mut state_guard) if state_guard.has_destructor && !state_guard.is_destructed => {
                state_guard.is_destructed = true;
                true
            }
            _ => false,
        };
        if !should_queue {
            return;
        }
        let revived_handle = ObjectHandle {
            object_storage: Rc::clone(&self.object_storage),
        };
        let push_result = PENDING_DESTRUCTOR_QUEUE.try_with(|pending_queue| {
            if let Ok(mut queue_guard) = pending_queue.try_borrow_mut() {
                queue_guard.push_back(revived_handle);
                signal_release_work();
            }
            // If the queue is in use (it never is while a handle is
            // dropped), the revived handle is dropped here and the object
            // freed without its destructor.
        });
        // The thread is ending: free the object without its destructor.
        let _ = push_result;
    }
}

impl fmt::Debug for ObjectHandle {
    fn fmt(&self, output_formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            output_formatter,
            "{:?}#{}",
            self.object_storage.class_name, self.object_storage.object_id
        )
    }
}

/// Whether any released objects are waiting for `__destruct`.
#[inline]
pub fn has_pending_destructor_items() -> bool {
    HAS_RELEASE_WORK
        .try_with(|work_flag| work_flag.get())
        .unwrap_or(false)
}

/// Objects whose last handle went away and whose destructor must run now.
/// The engine calls this after every operation that can release values,
/// and runs each `__destruct` in order.
pub fn take_pending_destructor_items() -> Vec<ObjectHandle> {
    let taken_items = PENDING_DESTRUCTOR_QUEUE
        .try_with(|pending_queue| {
            let taken_queue = std::mem::take(&mut *pending_queue.borrow_mut());
            Vec::from(taken_queue)
        })
        .unwrap_or_default();
    let is_requested = crate::cycle_collector::is_collection_requested();
    let _ = HAS_RELEASE_WORK.try_with(|work_flag| work_flag.set(is_requested));
    taken_items
}

/// Tells the engine there is work for its next safe point (a destructor
/// to run or a cycle collection).
pub(crate) fn signal_release_work() {
    let _ = HAS_RELEASE_WORK.try_with(|work_flag| work_flag.set(true));
}

/// The live object with this id, if any.
pub fn find_live_object(object_id: u32) -> Option<ObjectHandle> {
    OBJECT_STORE
        .try_with(|object_store| {
            let store_guard = object_store.borrow();
            let slot_entry = store_guard
                .slot_items
                .get(object_id.checked_sub(1)? as usize)?;
            let object_storage = slot_entry.as_ref()?.upgrade()?;
            Some(ObjectHandle { object_storage })
        })
        .ok()
        .flatten()
}

/// One more than the highest object id handed out so far (php-src's
/// `objects_store.top`).
pub fn get_object_id_limit() -> u32 {
    OBJECT_STORE
        .try_with(|object_store| object_store.borrow().slot_items.len() as u32 + 1)
        .unwrap_or(1)
}

/// The number of objects whose memory has not been freed yet (including
/// objects waiting for their destructor).
pub fn get_live_object_count() -> usize {
    OBJECT_STORE
        .try_with(|object_store| {
            let store_guard = object_store.borrow();
            store_guard.slot_items.len() - store_guard.free_id_items.len()
        })
        .unwrap_or(0)
}

/// Every live object, by increasing id (the order of PHP's object store).
pub(crate) fn collect_store_object_items() -> Vec<ObjectHandle> {
    OBJECT_STORE
        .try_with(|object_store| {
            object_store
                .borrow()
                .slot_items
                .iter()
                .filter_map(|slot_entry| slot_entry.as_ref()?.upgrade())
                .map(|object_storage| ObjectHandle { object_storage })
                .collect()
        })
        .unwrap_or_default()
}

/// Drops `released_value` through the work list, so freeing deeply nested
/// objects never recurses.
pub(crate) fn release_value_deferred(released_value: PhpValue) {
    run_release_work(ReleaseWork::PlainValue(released_value));
}

/// Forgets every id when no object is alive, so the next request starts
/// again at id 1. Returns whether the store was reset.
pub(crate) fn reset_empty_object_store() -> bool {
    OBJECT_STORE
        .try_with(|object_store| {
            let Ok(mut store_guard) = object_store.try_borrow_mut() else {
                return false;
            };
            if store_guard.slot_items.len() != store_guard.free_id_items.len() {
                return false;
            }
            store_guard.slot_items.clear();
            store_guard.free_id_items.clear();
            true
        })
        .unwrap_or(false)
}

thread_local! {
    static OBJECT_STORE: RefCell<ObjectStore> = const {
        RefCell::new(ObjectStore {
            slot_items: Vec::new(),
            free_id_items: Vec::new(),
        })
    };
    static PENDING_DESTRUCTOR_QUEUE: RefCell<VecDeque<ObjectHandle>> =
        const { RefCell::new(VecDeque::new()) };
    /// Whether the pending queue may hold objects or a cycle collection
    /// was asked for: one flag for the check after every instruction.
    static HAS_RELEASE_WORK: Cell<bool> = const { Cell::new(false) };
    static RELEASE_WORK_STACK: RefCell<Vec<ReleaseWork>> = const { RefCell::new(Vec::new()) };
    static IS_RELEASE_RUNNING: Cell<bool> = const { Cell::new(false) };
}

/// PHP's `zend_objects_store`: one slot per id (`id - 1`), and the freed
/// ids, the most recently freed last.
struct ObjectStore {
    slot_items: Vec<Option<Weak<ObjectStorage>>>,
    free_id_items: Vec<u32>,
}

impl ObjectStore {
    fn reserve_object_id(&mut self) -> u32 {
        if let Some(free_id) = self.free_id_items.pop() {
            return free_id;
        }
        self.slot_items.push(None);
        u32::try_from(self.slot_items.len()).expect("too many objects")
    }

    fn release_object_id(&mut self, object_id: u32) {
        let slot_index = (object_id - 1) as usize;
        if let Some(slot_entry) = self.slot_items.get_mut(slot_index)
            && slot_entry.take().is_some()
        {
            self.free_id_items.push(object_id);
        }
    }
}

pub(crate) struct ObjectStorage {
    object_id: u32,
    class_name: PhpString,
    /// See [`ObjectHandle::read_class_slot`].
    class_slot: Cell<u32>,
    pub(crate) object_state: RefCell<ObjectState>,
    /// Where the cycle collector's root buffer holds this object, if it
    /// does (see [`crate::cycle_collector`]).
    pub(crate) root_mark: RootMark,
    /// Whether the cycle collector already gave the id back while freeing
    /// the object as garbage (php-src frees the handle at once; the memory
    /// goes when the rest of the garbage lets go of it).
    is_id_released: Cell<bool>,
}

impl ObjectStorage {
    /// Gives the object's id back now (the cycle collector freeing it),
    /// so it is not given back again when the memory goes.
    pub(crate) fn release_id_early(&self) {
        if self.is_id_released.replace(true) {
            return;
        }
        let _ = OBJECT_STORE.try_with(|object_store| {
            if let Ok(mut store_guard) = object_store.try_borrow_mut() {
                store_guard.release_object_id(self.object_id);
            }
        });
    }
}

impl Drop for ObjectStorage {
    fn drop(&mut self) {
        if self.root_mark.is_buffered() {
            cycle_collector::remove_object_root(self);
        }
        let content_items = self.object_state.get_mut().take_owned_content();
        if self.is_id_released.get() {
            for content_item in content_items {
                run_release_work(ReleaseWork::PlainValue(content_item));
            }
            return;
        }
        run_release_work(ReleaseWork::ObjectContent {
            content_items,
            object_id: self.object_id,
        });
    }
}

pub(crate) struct ObjectState {
    /// Created on the first write, so objects without properties never
    /// allocate a table.
    pub(crate) property_table: Option<PhpArray>,
    pub(crate) has_destructor: bool,
    /// The destructor ran or is queued: it never runs again.
    pub(crate) is_destructed: bool,
    /// Compares only as the same object (an enum case).
    is_uncomparable: bool,
    /// Data the engine keeps for a built-in kind of object (a closure's
    /// function and captured variables).
    pub(crate) native_payload: Option<Rc<dyn ObjectPayload>>,
    /// A lazy object's state (PHP 8.4's lazy ghosts and proxies).
    pub(crate) lazy_state: Option<LazyState>,
    /// A value the object owns, standing in for a property in tests that
    /// can't build a property table.
    #[cfg(test)]
    pub(crate) attached_value: PhpValue,
}

impl ObjectState {
    pub(crate) fn take_owned_content(&mut self) -> Vec<PhpValue> {
        let mut content_items = Vec::new();
        if let Some(property_table) = self.property_table.take() {
            content_items.push(PhpValue::Array(property_table));
        }
        if let Some(native_payload) = self.native_payload.take() {
            content_items.extend(native_payload.take_owned_values());
        }
        match self.lazy_state.take() {
            Some(LazyState::Uninitialized {
                initializer_value, ..
            }) => content_items.push(initializer_value),
            Some(LazyState::InitializedProxy(instance_object)) => {
                content_items.push(PhpValue::Object(instance_object));
            }
            None => {}
        }
        #[cfg(test)]
        {
            let attached_value = std::mem::take(&mut self.attached_value);
            if !matches!(attached_value, PhpValue::Null) {
                content_items.push(attached_value);
            }
        }
        content_items
    }
}

enum ReleaseWork {
    /// Drop what a freed object owned, then release its id.
    ObjectContent {
        content_items: Vec<PhpValue>,
        object_id: u32,
    },
    PlainValue(PhpValue),
    ObjectId(u32),
}

/// Runs `first_work` and everything it leads to. A drop that happens while
/// the work list runs only pushes onto it, so the stack depth stays
/// constant. The work created by one step runs before older work, in the
/// order it was created, which is the order PHP's recursive freeing has.
fn run_release_work(first_work: ReleaseWork) {
    let push_result = RELEASE_WORK_STACK.try_with(|work_stack| {
        let Ok(mut stack_guard) = work_stack.try_borrow_mut() else {
            return Err(());
        };
        stack_guard.push(first_work);
        Ok(())
    });
    let Ok(Ok(())) = push_result else {
        // The thread is ending (or the work list is in use, which never
        // happens): the work item was dropped inline.
        return;
    };
    if IS_RELEASE_RUNNING.with(|running_flag| running_flag.replace(true)) {
        return;
    }
    loop {
        let next_work = RELEASE_WORK_STACK.with(|work_stack| work_stack.borrow_mut().pop());
        let Some(next_work) = next_work else {
            break;
        };
        let content_items = match next_work {
            ReleaseWork::ObjectContent {
                content_items,
                object_id,
            } => {
                push_release_work(ReleaseWork::ObjectId(object_id));
                content_items
            }
            ReleaseWork::PlainValue(released_value) => vec![released_value],
            ReleaseWork::ObjectId(object_id) => {
                let _ = OBJECT_STORE.try_with(|object_store| {
                    if let Ok(mut store_guard) = object_store.try_borrow_mut() {
                        store_guard.release_object_id(object_id);
                    }
                });
                continue;
            }
        };
        let stack_length = RELEASE_WORK_STACK.with(|work_stack| work_stack.borrow().len());
        drop(content_items);
        RELEASE_WORK_STACK.with(|work_stack| work_stack.borrow_mut()[stack_length..].reverse());
    }
    IS_RELEASE_RUNNING.with(|running_flag| running_flag.set(false));
}

fn push_release_work(release_work: ReleaseWork) {
    RELEASE_WORK_STACK.with(|work_stack| work_stack.borrow_mut().push(release_work));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::php_reference::PhpReference;
    use crate::request_memory::release_request_memory;

    fn create_plain_object() -> ObjectHandle {
        ObjectHandle::create_object(PhpString::from("stdClass"), false)
    }

    fn create_destructor_object() -> ObjectHandle {
        ObjectHandle::create_object(PhpString::from("Demo"), true)
    }

    /// Starts each test with an empty store (tests may share a thread).
    fn reset_object_store() {
        release_request_memory();
        assert_eq!(get_live_object_count(), 0);
        assert!(reset_empty_object_store());
    }

    fn collect_object_id_items(handle_items: &[ObjectHandle]) -> Vec<u32> {
        handle_items
            .iter()
            .map(|object_handle| object_handle.get_object_id())
            .collect()
    }

    #[test]
    fn test_object_id_reuse_order() {
        // php8.5: $a,$b,$c = new; unset($a); unset($b); $d,$e,$f = new
        // gives ids 2, 1, 4.
        reset_object_store();
        let first_object = create_plain_object();
        let second_object = create_plain_object();
        let third_object = create_plain_object();
        assert_eq!(first_object.get_object_id(), 1);
        assert_eq!(second_object.get_object_id(), 2);
        assert_eq!(third_object.get_object_id(), 3);
        drop(first_object);
        drop(second_object);
        assert_eq!(get_live_object_count(), 1);
        let fourth_object = create_plain_object();
        let fifth_object = create_plain_object();
        let sixth_object = create_plain_object();
        assert_eq!(
            collect_object_id_items(&[fourth_object, fifth_object, sixth_object]),
            vec![2, 1, 4]
        );
    }

    #[test]
    fn test_identity_and_class_name() {
        reset_object_store();
        let first_object = create_plain_object();
        let copied_handle = first_object.clone();
        let other_object = create_plain_object();
        assert!(first_object.is_same_object(&copied_handle));
        assert!(!first_object.is_same_object(&other_object));
        assert_eq!(first_object.get_class_name(), PhpString::from("stdClass"));
        assert_eq!(first_object.get_handle_count(), 2);
        assert_eq!(format!("{first_object:?}"), "\"stdClass\"#1");
    }

    #[test]
    fn test_destructor_queued_on_last_handle() {
        reset_object_store();
        let demo_object = create_destructor_object();
        let copied_handle = demo_object.clone();
        drop(demo_object);
        assert!(take_pending_destructor_items().is_empty());
        assert!(copied_handle.has_pending_destructor());
        drop(copied_handle);
        let pending_items = take_pending_destructor_items();
        assert_eq!(collect_object_id_items(&pending_items), vec![1]);
        assert!(!pending_items[0].has_pending_destructor());
        // The id stays taken until the memory is freed.
        assert_eq!(create_plain_object().get_object_id(), 2);
        assert_eq!(get_live_object_count(), 1);
        drop(pending_items);
        assert!(take_pending_destructor_items().is_empty());
        assert_eq!(get_live_object_count(), 0);
        assert_eq!(create_plain_object().get_object_id(), 1);
    }

    #[test]
    fn test_object_without_destructor_freed_at_once() {
        reset_object_store();
        let plain_object = create_plain_object();
        drop(plain_object);
        assert!(take_pending_destructor_items().is_empty());
        assert_eq!(get_live_object_count(), 0);
    }

    #[test]
    fn test_destructor_queue_order() {
        reset_object_store();
        let first_object = create_destructor_object();
        let second_object = create_destructor_object();
        let third_object = create_destructor_object();
        drop(second_object);
        drop(third_object);
        drop(first_object);
        let pending_items = take_pending_destructor_items();
        assert_eq!(collect_object_id_items(&pending_items), vec![2, 3, 1]);
    }

    #[test]
    fn test_ids_released_after_destructor() {
        // php8.5 (gc off): $a,$b with __destruct; unset($a); unset($b);
        // then two new objects get ids 2, 1.
        reset_object_store();
        let first_object = create_destructor_object();
        let second_object = create_destructor_object();
        drop(first_object);
        for pending_object in take_pending_destructor_items() {
            pending_object.mark_destructed();
        }
        drop(second_object);
        for pending_object in take_pending_destructor_items() {
            pending_object.mark_destructed();
        }
        let third_object = create_plain_object();
        let fourth_object = create_plain_object();
        assert_eq!(
            collect_object_id_items(&[third_object, fourth_object]),
            vec![2, 1]
        );
    }

    #[test]
    fn test_object_created_inside_destructor() {
        // php8.5: $a (with __destruct), $b; unset($a): the destructor's
        // new object gets id 3; after that a new object gets id 1.
        reset_object_store();
        let first_object = create_destructor_object();
        let _second_object = create_plain_object();
        drop(first_object);
        let pending_items = take_pending_destructor_items();
        for pending_object in pending_items {
            pending_object.mark_destructed();
            let local_object = create_plain_object();
            assert_eq!(local_object.get_object_id(), 3);
            drop(local_object);
            drop(pending_object);
        }
        assert_eq!(create_plain_object().get_object_id(), 1);
    }

    #[test]
    fn test_resurrection_never_runs_destructor_twice() {
        // php8.5 (gc off): the destructor stores $this in a static; the
        // object lives on with the same id; clearing the static frees it
        // without a second destructor call.
        reset_object_store();
        let demo_object = create_destructor_object();
        drop(demo_object);
        let pending_items = take_pending_destructor_items();
        assert_eq!(pending_items.len(), 1);
        let kept_handle = pending_items[0].clone();
        drop(pending_items);
        assert!(take_pending_destructor_items().is_empty());
        assert_eq!(kept_handle.get_object_id(), 1);
        assert_eq!(get_live_object_count(), 1);
        drop(kept_handle);
        assert!(take_pending_destructor_items().is_empty());
        assert_eq!(get_live_object_count(), 0);
        assert_eq!(create_plain_object().get_object_id(), 1);
    }

    #[test]
    fn test_mark_destructed_skips_queue() {
        reset_object_store();
        let demo_object = create_destructor_object();
        demo_object.mark_destructed();
        drop(demo_object);
        assert!(take_pending_destructor_items().is_empty());
        assert_eq!(get_live_object_count(), 0);
    }

    #[test]
    fn test_nested_chain_free_order() {
        // php8.5 (gc off): $a->p = new; $a->p->q = new; unset($a): the
        // next three objects get ids 1, 2, 3.
        reset_object_store();
        let outer_object = create_plain_object();
        let middle_object = create_plain_object();
        let inner_object = create_plain_object();
        middle_object.set_attached_value(PhpValue::Object(inner_object));
        outer_object.set_attached_value(PhpValue::Object(middle_object));
        drop(outer_object);
        assert_eq!(get_live_object_count(), 0);
        let new_object_items: Vec<ObjectHandle> = (0..3).map(|_| create_plain_object()).collect();
        assert_eq!(collect_object_id_items(&new_object_items), vec![1, 2, 3]);
    }

    #[test]
    fn test_deep_chain_drop_without_overflow() {
        // php8.5 itself crashes (segfault) on this chain; nphp frees it.
        reset_object_store();
        let mut head_object = create_plain_object();
        for _ in 1..100_000 {
            let next_object = create_plain_object();
            next_object.set_attached_value(PhpValue::Object(head_object));
            head_object = next_object;
        }
        assert_eq!(get_live_object_count(), 100_000);
        drop(head_object);
        assert_eq!(get_live_object_count(), 0);
    }

    #[test]
    fn test_deep_chain_with_destructor_in_middle() {
        reset_object_store();
        let mut head_object = create_plain_object();
        for chain_index in 1..1_000 {
            let next_object =
                ObjectHandle::create_object(PhpString::from("Demo"), chain_index == 500);
            next_object.set_attached_value(PhpValue::Object(head_object));
            head_object = next_object;
        }
        drop(head_object);
        // Freeing stops at the object with a destructor.
        assert_eq!(get_live_object_count(), 501);
        let pending_items = take_pending_destructor_items();
        assert_eq!(pending_items.len(), 1);
        drop(pending_items);
        assert_eq!(get_live_object_count(), 0);
    }

    #[test]
    fn test_live_objects_in_id_order() {
        // php8.5: at script end, objects kept alive by cycles get their
        // destructors in id order: $a,$b,$c; unset($a); $d = new (id 1)
        // prints d, b, c.
        reset_object_store();
        let first_object = create_plain_object();
        let second_object = create_plain_object();
        let third_object = create_plain_object();
        drop(first_object);
        let fourth_object = create_plain_object();
        let live_items = crate::request_memory::collect_live_object_items();
        assert_eq!(collect_object_id_items(&live_items), vec![1, 2, 3]);
        assert!(live_items[0].is_same_object(&fourth_object));
        drop((second_object, third_object));
    }

    #[test]
    fn test_thread_exit_with_pending_destructor() {
        let worker_thread = std::thread::spawn(|| {
            // The thread ends with an object waiting for its destructor.
            let demo_object = create_destructor_object();
            demo_object.set_attached_value(PhpValue::Object(create_plain_object()));
            drop(demo_object);
            assert_eq!(get_live_object_count(), 2);
        });
        assert!(worker_thread.join().is_ok());
    }

    #[test]
    fn test_property_read_write_remove() {
        reset_object_store();
        let plain_object = create_plain_object();
        let first_name = PhpString::from("first");
        let second_name = PhpString::from("second");
        assert!(plain_object.read_property(&first_name).is_none());
        plain_object.write_property(first_name.clone(), PhpValue::Int(1));
        plain_object.write_property(second_name.clone(), PhpValue::Int(2));
        plain_object.write_property(first_name.clone(), PhpValue::Int(3));
        assert!(matches!(
            plain_object.read_property(&first_name),
            Some(PhpValue::Int(3))
        ));
        let key_items: Vec<ArrayKey> = plain_object
            .get_property_table()
            .iterate_entry_items()
            .map(|(entry_key, _)| entry_key)
            .collect();
        assert_eq!(
            key_items,
            vec![
                ArrayKey::String(first_name.clone()),
                ArrayKey::String(second_name)
            ]
        );
        assert!(matches!(
            plain_object.remove_property(&first_name),
            Some(PhpValue::Int(3))
        ));
        assert!(plain_object.read_property(&first_name).is_none());
        // A numeric property name stays a string key.
        plain_object.write_property(PhpString::from("0"), PhpValue::Int(4));
        assert!(
            plain_object
                .get_property_table()
                .contains_key(&ArrayKey::String(PhpString::from("0")))
        );
    }

    #[test]
    fn test_reference_property_kept() {
        reset_object_store();
        let plain_object = create_plain_object();
        let shared_reference = PhpReference::create_reference(PhpValue::Int(1));
        let property_name = PhpString::from("bound");
        plain_object.write_property(
            property_name.clone(),
            PhpValue::Reference(shared_reference.clone()),
        );
        shared_reference.set_value(PhpValue::Int(2));
        let Some(PhpValue::Reference(read_reference)) = plain_object.read_property(&property_name)
        else {
            panic!("the property should hold the reference");
        };
        assert!(read_reference.is_same_reference(&shared_reference));
        assert!(matches!(read_reference.get_value(), PhpValue::Int(2)));
    }

    #[test]
    fn test_property_overwrite_queues_destructor() {
        // php8.5: $a = new D(1); $a = new D(2): d1 runs at the assignment.
        reset_object_store();
        let holder_object = create_plain_object();
        let property_name = PhpString::from("held");
        holder_object.write_property(
            property_name.clone(),
            PhpValue::Object(create_destructor_object()),
        );
        holder_object.write_property(property_name, PhpValue::Object(create_destructor_object()));
        assert_eq!(
            collect_object_id_items(&take_pending_destructor_items()),
            vec![2]
        );
    }

    #[test]
    fn test_sibling_free_order() {
        // php8.5 (gc off): $a->p = [new, new]; unset($a): the next three
        // objects get ids 1, 3, 2.
        reset_object_store();
        let outer_object = create_plain_object();
        let sibling_array = PhpArray::create_list(vec![
            PhpValue::Object(create_plain_object()),
            PhpValue::Object(create_plain_object()),
        ]);
        outer_object.write_property(PhpString::from("p"), PhpValue::Array(sibling_array));
        drop(outer_object);
        let new_object_items: Vec<ObjectHandle> = (0..3).map(|_| create_plain_object()).collect();
        assert_eq!(collect_object_id_items(&new_object_items), vec![1, 3, 2]);
    }

    #[test]
    fn test_deep_property_chain_drop_without_overflow() {
        reset_object_store();
        let next_name = PhpString::from("next");
        let mut head_object = create_plain_object();
        for _ in 1..100_000 {
            let next_object = create_plain_object();
            next_object.write_property(next_name.clone(), PhpValue::Object(head_object));
            head_object = next_object;
        }
        drop(head_object);
        assert_eq!(get_live_object_count(), 0);
    }
}
