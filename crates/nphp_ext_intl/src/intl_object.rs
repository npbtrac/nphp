//! What every intl object shares (php-src's `intl_object` and the
//! `INTL_METHOD_*` macros of `intl_data.h`): the Rust data of the object,
//! its own last error, and the error checks a method ends with.
//!
//! The state is never borrowed while the engine runs PHP code (a warning
//! can call an error handler that uses the same object): a method copies
//! the ICU handle out, calls ICU, stores the error and only then reports.

use std::cell::{RefCell, RefMut};
use std::rc::Rc;

use nphp_ext_api::{NativeContext, NativeError, ObjectHandle, ObjectPayload, PhpValue};

use crate::intl_error::{IntlError, reset_global_error, set_object_custom_message};

/// The Rust data of one intl class.
pub(crate) trait IntlObjectState: Default + 'static {
    /// The `Error` a method of an unconstructed object throws.
    const UNCONSTRUCTED_TEXT: &'static str;
    /// Whether the class has no `clone` handler.
    const IS_UNCLONEABLE: bool = false;

    fn is_constructed(&self) -> bool;

    fn get_object_error(&mut self) -> &mut IntlError;

    /// The state of a clone; `Err` with the `Error`'s message when the
    /// object can't be cloned.
    fn clone_state(&self) -> Result<Self, String>;
}

/// An intl object's payload.
pub(crate) struct IntlPayload<StateType: IntlObjectState> {
    pub(crate) state_cell: RefCell<StateType>,
}

impl<StateType: IntlObjectState> IntlPayload<StateType> {
    pub(crate) fn create_payload() -> Rc<dyn ObjectPayload> {
        Rc::new(IntlPayload {
            state_cell: RefCell::new(StateType::default()),
        })
    }
}

impl<StateType: IntlObjectState> ObjectPayload for IntlPayload<StateType> {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        let cloned_state = self.state_cell.try_borrow().ok()?.clone_state().ok()?;
        Some(Rc::new(IntlPayload {
            state_cell: RefCell::new(cloned_state),
        }))
    }

    fn is_uncloneable(&self) -> bool {
        StateType::IS_UNCLONEABLE
    }

    fn describe_clone_error(&self) -> Option<String> {
        if StateType::IS_UNCLONEABLE {
            return None;
        }
        self.state_cell.try_borrow().ok()?.clone_state().err()
    }
}

/// An object's intl payload of this class.
pub(crate) struct IntlTarget<StateType: IntlObjectState> {
    pub(crate) object_handle: ObjectHandle,
    payload_handle: Rc<dyn ObjectPayload>,
    _state_marker: std::marker::PhantomData<StateType>,
}

impl<StateType: IntlObjectState> IntlTarget<StateType> {
    /// The object's payload; `None` when the object has another kind.
    pub(crate) fn find_target(object_handle: &ObjectHandle) -> Option<Self> {
        let payload_handle = object_handle.get_native_payload()?;
        payload_handle
            .as_any()
            .downcast_ref::<IntlPayload<StateType>>()?;
        Some(IntlTarget {
            object_handle: object_handle.clone(),
            payload_handle,
            _state_marker: std::marker::PhantomData,
        })
    }

    pub(crate) fn borrow_state(&self) -> RefMut<'_, StateType> {
        self.payload_handle
            .as_any()
            .downcast_ref::<IntlPayload<StateType>>()
            .expect("checked in find_target")
            .state_cell
            .borrow_mut()
    }

    /// The object's last error code.
    pub(crate) fn get_error_code(&self) -> i32 {
        self.borrow_state().get_object_error().error_code
    }

    pub(crate) fn set_error_code(&self, error_code: i32) {
        self.borrow_state().get_object_error().error_code = error_code;
    }

    /// `INTL_METHOD_CHECK_STATUS`: the global error code becomes the
    /// object's; on failure both get the message. True on failure.
    pub(crate) fn check_status(
        &self,
        native_context: &mut dyn NativeContext,
        error_text: &str,
    ) -> bool {
        let error_code = self.get_error_code();
        crate::intl_error::set_global_error_code(native_context, error_code);
        if !nphp_icu_sys::is_icu_failure(error_code) {
            return false;
        }
        self.set_both_custom_message(native_context, error_text);
        true
    }

    /// `intl_errors_set_custom_msg(obj, msg)`.
    pub(crate) fn set_both_custom_message(
        &self,
        native_context: &mut dyn NativeContext,
        error_text: &str,
    ) {
        let mut object_error = std::mem::take(self.borrow_state().get_object_error());
        set_object_custom_message(native_context, &mut object_error, error_text);
        *self.borrow_state().get_object_error() = object_error;
        crate::intl_error::set_global_custom_message(native_context, error_text);
    }

    /// `intl_errors_set(obj, code, msg)`.
    pub(crate) fn set_both_error(
        &self,
        native_context: &mut dyn NativeContext,
        error_code: i32,
        error_text: &str,
    ) {
        self.set_error_code(error_code);
        crate::intl_error::set_global_error_code(native_context, error_code);
        self.set_both_custom_message(native_context, error_text);
    }
}

/// The object a method or its function form works on (`$this`, or the
/// first argument), and the index of the first argument after it.
pub(crate) fn read_target_object(native_context: &mut dyn NativeContext) -> (ObjectHandle, usize) {
    if let Some(this_object) = native_context.get_this_object() {
        return (this_object, 0);
    }
    match native_context.read_argument(0) {
        PhpValue::Object(object_handle) => (object_handle, 1),
        _ => (ObjectHandle::create_object("stdClass".into(), false), 1),
    }
}

/// `*_METHOD_FETCH_OBJECT`: resets the errors and finds the constructed
/// object; "Found unconstructed ..." otherwise.
pub(crate) fn fetch_constructed_target<StateType: IntlObjectState>(
    native_context: &mut dyn NativeContext,
) -> Result<(IntlTarget<StateType>, usize), NativeError> {
    reset_global_error(native_context);
    let (object_handle, argument_offset) = read_target_object(native_context);
    let Some(intl_target) = IntlTarget::<StateType>::find_target(&object_handle) else {
        return Err(NativeError::create_throw(
            "Error",
            StateType::UNCONSTRUCTED_TEXT.to_string(),
        ));
    };
    {
        let mut object_state = intl_target.borrow_state();
        object_state.get_object_error().reset_error();
        if !object_state.is_constructed() {
            drop(object_state);
            return Err(NativeError::create_throw(
                "Error",
                StateType::UNCONSTRUCTED_TEXT.to_string(),
            ));
        }
    }
    Ok((intl_target, argument_offset))
}

/// The object a `create()` function or a constructor fills: `$this`, or a
/// new object of the class (php-src's `object_init_ex()`).
pub(crate) fn make_construct_target<StateType: IntlObjectState>(
    native_context: &mut dyn NativeContext,
    class_name: &str,
    is_constructor: bool,
) -> Result<IntlTarget<StateType>, NativeError> {
    let object_handle = if is_constructor {
        native_context
            .get_this_object()
            .ok_or_else(|| NativeError::create_throw("Error", "Cannot call constructor"))?
    } else {
        native_context.create_bare_object(class_name)?
    };
    IntlTarget::<StateType>::find_target(&object_handle).ok_or_else(|| {
        NativeError::create_throw("Error", format!("Found unconstructed {class_name}"))
    })
}

/// What a constructor helper returns: whether it filled the object.
pub(crate) type ConstructResult = Result<bool, NativeError>;

/// Finishes a `create()` or `__construct()`: the object, null for a
/// failed `create()`.
pub(crate) fn finish_construct<StateType: IntlObjectState>(
    intl_target: IntlTarget<StateType>,
    is_constructor: bool,
    construct_result: ConstructResult,
) -> Result<PhpValue, NativeError> {
    let is_filled = construct_result?;
    if is_constructor {
        return Ok(PhpValue::Null);
    }
    if is_filled {
        Ok(PhpValue::Object(intl_target.object_handle))
    } else {
        Ok(PhpValue::Null)
    }
}
