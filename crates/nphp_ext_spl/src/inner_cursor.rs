//! php-src's `zend_object_iterator` over an `Iterator` object, as the SPL
//! iterators keep one for their inner iterator (`spl_dual_it_object`'s
//! `inner.iterator`, each level of a `RecursiveIteratorIterator`).
//!
//! Every step calls the iterator's own method, as php-src's
//! `zend_user_iterator` does, and `current()` is called once per position:
//! its value is kept until the next `next()` or `rewind()`, which PHP code
//! can observe. php-src's iterator is an object of its own, so it takes an
//! object id; the cursor holds one too, so later objects get the ids they
//! get in PHP.

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, ObjectHandle, PhpString,
    PhpValue,
};

/// An iteration over an `Iterator` object through its methods.
pub(crate) struct InnerCursor {
    iterator_object: ObjectHandle,
    /// Whether `current()`'s value is kept until the cursor moves
    /// (`zend_user_iterator`); php-src's own iterator over an
    /// `ArrayIterator` reads the array each time.
    is_value_cached: bool,
    cached_value: RefCell<Option<PhpValue>>,
    _iterator_id_holder: ObjectHandle,
}

impl InnerCursor {
    /// A cursor over `iterator_object` that keeps `current()`'s value; a
    /// generator that finished can't be iterated again, as php-src's
    /// `zend_generator_get_iterator` refuses it.
    pub(crate) fn create_cursor(
        native_context: &mut dyn NativeContext,
        iterator_object: ObjectHandle,
    ) -> Result<Rc<Self>, NativeError> {
        if native_context.is_instance_of(&iterator_object, "Generator") {
            native_context.resolve_iterator(&iterator_object)?;
        }
        Ok(Self::create_cursor_with_cache(iterator_object, true))
    }

    pub(crate) fn create_cursor_with_cache(
        iterator_object: ObjectHandle,
        is_value_cached: bool,
    ) -> Rc<Self> {
        Rc::new(InnerCursor {
            iterator_object,
            is_value_cached,
            cached_value: RefCell::new(None),
            _iterator_id_holder: ObjectHandle::create_object(
                PhpString::from("InternalIterator"),
                false,
            ),
        })
    }

    pub(crate) fn get_iterator_object(&self) -> &ObjectHandle {
        &self.iterator_object
    }

    pub(crate) fn rewind_cursor(
        &self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        self.invalidate_cursor_value();
        native_context.call_method(&self.iterator_object, "rewind", Vec::new())?;
        Ok(())
    }

    pub(crate) fn is_cursor_valid(
        &self,
        native_context: &mut dyn NativeContext,
    ) -> Result<bool, NativeError> {
        let valid_value = native_context.call_method(&self.iterator_object, "valid", Vec::new())?;
        Ok(native_context.convert_to_bool(&valid_value))
    }

    /// `current()`, called once per position.
    pub(crate) fn read_cursor_value(&self, native_context: &mut dyn NativeContext) -> NativeResult {
        if self.is_value_cached
            && let Some(cached_value) = self.cached_value.borrow().clone()
        {
            return Ok(cached_value);
        }
        let current_value = native_context
            .call_method(&self.iterator_object, "current", Vec::new())?
            .resolve_reference();
        if self.is_value_cached {
            *self.cached_value.borrow_mut() = Some(current_value.clone());
        }
        Ok(current_value)
    }

    pub(crate) fn read_cursor_key(&self, native_context: &mut dyn NativeContext) -> NativeResult {
        Ok(native_context
            .call_method(&self.iterator_object, "key", Vec::new())?
            .resolve_reference())
    }

    pub(crate) fn move_cursor_forward(
        &self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        self.invalidate_cursor_value();
        native_context.call_method(&self.iterator_object, "next", Vec::new())?;
        Ok(())
    }

    /// Forgets the kept `current()` value (php-src's
    /// `invalidate_current`).
    pub(crate) fn invalidate_cursor_value(&self) {
        let old_value = self.cached_value.borrow_mut().take();
        drop(old_value);
    }
}
