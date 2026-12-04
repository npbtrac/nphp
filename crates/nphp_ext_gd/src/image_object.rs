//! `GdImage` objects (php-src's `php_gd_image_object`): each holds the
//! libgd image it was made with and destroys it when it is freed. They
//! can't be made with `new`, cloned or serialized.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use nphp_ext_api::{NativeContext, NativeError, ObjectPayload, PhpValue};
use nphp_libgd_sys as gd_sys;

/// The data of a `GdImage`.
pub(crate) struct ImagePayload {
    image_pointer: Cell<gd_sys::gdImagePtr>,
    /// The `GdImage`s libgd points to from this image (its tile and its
    /// brush), kept alive while it does: php-src leaves that to the
    /// script, nphp must not read freed memory.
    linked_image_items: RefCell<Vec<PhpValue>>,
}

impl ImagePayload {
    pub(crate) fn get_image_pointer(&self) -> gd_sys::gdImagePtr {
        self.image_pointer.get()
    }

    /// Keeps a `GdImage` alive as long as this image (its tile or brush).
    pub(crate) fn keep_linked_image(&self, linked_image: PhpValue) {
        self.linked_image_items.borrow_mut().push(linked_image);
    }
}

impl Drop for ImagePayload {
    fn drop(&mut self) {
        let image_pointer = self.image_pointer.replace(std::ptr::null_mut());
        if !image_pointer.is_null() {
            // SAFETY: the payload owns the image; it is destroyed once.
            unsafe { gd_sys::gdImageDestroy(image_pointer) };
        }
    }
}

impl ObjectPayload for ImagePayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        std::mem::take(&mut *self.linked_image_items.borrow_mut())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn describe_construct_error(&self) -> Option<String> {
        Some("You cannot initialize a GdImage object except through helper functions".to_string())
    }

    fn is_uncloneable(&self) -> bool {
        true
    }
}

/// The data of a `GdImage` made without an image (`new GdImage` fails
/// before it gets one).
pub(crate) fn create_unset_image_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(ImagePayload {
        image_pointer: Cell::new(std::ptr::null_mut()),
        linked_image_items: RefCell::new(Vec::new()),
    })
}

/// A new `GdImage` holding `image_pointer` (php-src's
/// `php_gd_assign_libgdimageptr_as_extgdimage()`).
pub(crate) fn create_image_value(
    native_context: &mut dyn NativeContext,
    image_pointer: gd_sys::gdImagePtr,
) -> Result<PhpValue, NativeError> {
    let image_payload = Rc::new(ImagePayload {
        image_pointer: Cell::new(image_pointer),
        linked_image_items: RefCell::new(Vec::new()),
    });
    let image_object = native_context.create_bare_object("GdImage")?;
    image_object.set_native_payload(image_payload);
    Ok(PhpValue::Object(image_object))
}

/// The libgd image of a `GdImage` value; null for anything else.
pub(crate) fn read_image_pointer(image_value: &PhpValue) -> gd_sys::gdImagePtr {
    find_image_payload(image_value).map_or(std::ptr::null_mut(), |object_payload| {
        object_payload
            .as_any()
            .downcast_ref::<ImagePayload>()
            .map_or(std::ptr::null_mut(), ImagePayload::get_image_pointer)
    })
}

/// The payload of a `GdImage` value.
pub(crate) fn find_image_payload(image_value: &PhpValue) -> Option<Rc<dyn ObjectPayload>> {
    let PhpValue::Object(image_object) = image_value.resolve_reference() else {
        return None;
    };
    let object_payload = image_object.get_native_payload()?;
    object_payload
        .as_any()
        .is::<ImagePayload>()
        .then_some(object_payload)
}

/// The libgd image of a `GdImage` parameter (the stub checks the type).
/// A `GdImage` without an image can't be made from PHP code; it is an
/// `Error` rather than a crash.
pub(crate) fn read_image_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<gd_sys::gdImagePtr, NativeError> {
    let image_pointer = read_image_pointer(&native_context.read_argument(parameter_index));
    if image_pointer.is_null() {
        return Err(NativeError::create_throw(
            "Error",
            "The GdImage object has no image",
        ));
    }
    Ok(image_pointer)
}
