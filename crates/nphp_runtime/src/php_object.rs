//! PHP objects: handles to shared, reference-counted storage.
//!
//! INTERFACE ONLY: the implementation is being written (see Epic 3).

use crate::php_array::PhpArray;
use crate::php_string::PhpString;
use crate::php_value::PhpValue;

/// A handle to an object. `$b = $a` clones the handle: both see the same
/// object. When the last handle goes away, the object's destructor is
/// queued (see [`take_pending_destructor_items`]) and its memory freed.
#[derive(Debug, Clone)]
pub struct ObjectHandle {}

impl ObjectHandle {
    /// Creates an object of class `class_name` with no properties. Its id
    /// (`spl_object_id()`, the `#3` in `var_dump`) is the lowest free one,
    /// as in PHP. `has_destructor` says whether the class has
    /// `__destruct`.
    pub fn create_object(class_name: PhpString, has_destructor: bool) -> Self {
        let _ = (class_name, has_destructor);
        todo!()
    }

    pub fn get_object_id(&self) -> u32 {
        todo!()
    }

    pub fn get_class_name(&self) -> PhpString {
        todo!()
    }

    /// Whether both handles are the same object (`===`).
    pub fn is_same_object(&self, other_handle: &ObjectHandle) -> bool {
        let _ = other_handle;
        todo!()
    }

    pub fn read_property(&self, property_name: &PhpString) -> Option<PhpValue> {
        let _ = property_name;
        todo!()
    }

    pub fn write_property(&self, property_name: PhpString, new_value: PhpValue) {
        let _ = (property_name, new_value);
        todo!()
    }

    pub fn remove_property(&self, property_name: &PhpString) -> Option<PhpValue> {
        let _ = property_name;
        todo!()
    }

    /// A snapshot of the properties in order (cheap: copy-on-write).
    pub fn get_property_table(&self) -> PhpArray {
        todo!()
    }

    /// Changes the property table in place.
    pub fn update_property_table<R>(&self, update_callback: impl FnOnce(&mut PhpArray) -> R) -> R {
        let _ = update_callback;
        todo!()
    }

    /// Marks the destructor as run, so it never runs twice.
    pub fn mark_destructed(&self) {
        todo!()
    }
}

/// Objects whose last handle went away and whose destructor must run now.
/// The engine calls this after every operation that can release values,
/// and runs each `__destruct` in order.
pub fn take_pending_destructor_items() -> Vec<ObjectHandle> {
    todo!()
}
