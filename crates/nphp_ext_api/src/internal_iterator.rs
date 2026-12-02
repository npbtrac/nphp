//! PHP's `InternalIterator`: the object an internal class's
//! `getIterator()` returns (`SplFixedArray`, later `DatePeriod`, ...),
//! wrapping the class's own iteration (php-src's `zend_object_iterator`).
//!
//! An extension makes one with [`create_internal_iterator`] and an
//! [`IterationCursor`]; the Core extension runs the methods. As in PHP,
//! the first call to any method rewinds the cursor, and the object can be
//! neither cloned nor serialized.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use nphp_runtime::php_object::ObjectPayload;
use nphp_runtime::{ObjectHandle, PhpValue};

use crate::{NativeContext, NativeError, NativeResult};

/// One internal class's iteration, as an `InternalIterator` drives it.
/// The cursor must not call PHP code that uses the same iterator object.
pub trait IterationCursor {
    fn rewind_cursor(&mut self, native_context: &mut dyn NativeContext) -> Result<(), NativeError>;

    fn is_cursor_valid(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<bool, NativeError>;

    fn read_cursor_value(&mut self, native_context: &mut dyn NativeContext) -> NativeResult;

    fn read_cursor_key(&mut self, native_context: &mut dyn NativeContext) -> NativeResult;

    fn move_cursor_forward(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError>;
}

/// The Rust data of an `InternalIterator` object.
pub struct InternalIteratorPayload {
    cursor_cell: RefCell<Box<dyn IterationCursor>>,
    is_rewound: Cell<bool>,
    /// Holds the object id of php-src's inner `zend_object_iterator`,
    /// which `getIterator()` makes next to the `InternalIterator`, so
    /// later objects get the ids they get in PHP.
    _iterator_id_holder: Option<ObjectHandle>,
}

impl ObjectPayload for InternalIteratorPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn describe_clone_error(&self) -> Option<String> {
        Some("Trying to clone an uncloneable object of class InternalIterator".to_string())
    }
}

impl InternalIteratorPayload {
    /// The data of an `InternalIterator` over `iteration_cursor`, for an
    /// [`ObjectPayload::create_iteration_payload`].
    pub fn create_payload(iteration_cursor: Box<dyn IterationCursor>) -> Rc<dyn ObjectPayload> {
        Rc::new(InternalIteratorPayload {
            cursor_cell: RefCell::new(iteration_cursor),
            is_rewound: Cell::new(false),
            _iterator_id_holder: None,
        })
    }

    /// Runs one step on the cursor, rewinding it first when this is the
    /// iterator's first use (`rewind()` itself always rewinds).
    pub fn run_cursor_step<ResultType>(
        &self,
        native_context: &mut dyn NativeContext,
        is_rewind_step: bool,
        cursor_step: impl FnOnce(
            &mut dyn IterationCursor,
            &mut dyn NativeContext,
        ) -> Result<ResultType, NativeError>,
    ) -> Result<ResultType, NativeError> {
        let Ok(mut cursor_guard) = self.cursor_cell.try_borrow_mut() else {
            return Err(NativeError::create_throw(
                "Error",
                "InternalIterator is already in use",
            ));
        };
        if is_rewind_step || !self.is_rewound.get() {
            self.is_rewound.set(true);
            cursor_guard.rewind_cursor(native_context)?;
        }
        cursor_step(cursor_guard.as_mut(), native_context)
    }
}

/// A new `InternalIterator` object over `iteration_cursor`.
pub fn create_internal_iterator(
    native_context: &mut dyn NativeContext,
    iteration_cursor: Box<dyn IterationCursor>,
) -> Result<ObjectHandle, NativeError> {
    // php-src makes the inner iterator first, then the `InternalIterator`.
    let iterator_id_holder =
        ObjectHandle::create_object(nphp_runtime::PhpString::from("InternalIterator"), false);
    let iterator_object = native_context.create_bare_object("InternalIterator")?;
    iterator_object.set_native_payload(Rc::new(InternalIteratorPayload {
        cursor_cell: RefCell::new(iteration_cursor),
        is_rewound: Cell::new(false),
        _iterator_id_holder: Some(iterator_id_holder),
    }));
    Ok(iterator_object)
}

/// The `InternalIterator` data of an object.
pub fn read_internal_iterator(object_handle: &ObjectHandle) -> Option<Rc<dyn ObjectPayload>> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<InternalIteratorPayload>())
}
