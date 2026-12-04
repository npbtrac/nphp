//! `SplFixedArray`, ported from php-src's `ext/spl/spl_fixedarray.c`: a
//! fixed number of elements, indexed from 0.
//!
//! As in PHP, the elements show as properties in `var_dump()`,
//! `print_r()`, `var_export()` and `(array)`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use nphp_ext_api::nphp_runtime::float_format::format_float;
use nphp_ext_api::nphp_runtime::php_object::ElementError;
use nphp_ext_api::nphp_runtime::value_conversion::check_float_fits_int;
use nphp_ext_api::{
    ArrayKey, InternalIteratorPayload, IterationCursor, NativeClass, NativeContext,
    NativeContextShortcut, NativeError, NativeHandler, NativeResult, ObjectHandle, ObjectPayload,
    PhpArray, PhpValue, RuntimeDiagnostic, create_internal_iterator,
};

use crate::read_this_object;

pub(crate) const FIXED_ARRAY_CLASS_ITEMS: &[NativeClass] = &[NativeClass {
    class_name: "SplFixedArray",
    create_payload: Some(create_fixed_array_payload),
}];

pub(crate) const FIXED_ARRAY_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("SplFixedArray", "__construct", run_fixed_array_construct),
    ("SplFixedArray", "__wakeup", run_fixed_array_wakeup),
    (
        "SplFixedArray",
        "__serialize",
        run_fixed_array_magic_serialize,
    ),
    (
        "SplFixedArray",
        "__unserialize",
        run_fixed_array_magic_unserialize,
    ),
    ("SplFixedArray", "count", run_fixed_array_count),
    ("SplFixedArray", "toArray", run_fixed_array_to_array),
    ("SplFixedArray", "fromArray", run_fixed_array_from_array),
    ("SplFixedArray", "getSize", run_fixed_array_count),
    ("SplFixedArray", "setSize", run_fixed_array_set_size),
    (
        "SplFixedArray",
        "offsetExists",
        run_fixed_array_offset_exists,
    ),
    ("SplFixedArray", "offsetGet", run_fixed_array_offset_get),
    ("SplFixedArray", "offsetSet", run_fixed_array_offset_set),
    ("SplFixedArray", "offsetUnset", run_fixed_array_offset_unset),
    ("SplFixedArray", "getIterator", run_fixed_array_get_iterator),
    ("SplFixedArray", "jsonSerialize", run_fixed_array_to_array),
];

/// The Rust data of a `SplFixedArray` object.
struct FixedArrayPayload {
    element_cell: RefCell<Vec<PhpValue>>,
    /// While `setSize()` destroys elements: the size the last call asked
    /// for (php-src's `cached_resize`), -1 otherwise. A destructor that
    /// resizes the array only changes it; the running resize applies it.
    resize_target: Cell<i64>,
}

impl ObjectPayload for FixedArrayPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        std::mem::take(&mut *self.element_cell.borrow_mut())
    }

    /// The elements (php-src's `spl_fixedarray_object_get_gc`).
    fn visit_held_values(
        &self,
        value_visitor: &mut dyn FnMut(nphp_ext_api::nphp_runtime::php_object::HeldValue<'_>),
    ) -> bool {
        let Ok(element_items) = self.element_cell.try_borrow() else {
            return false;
        };
        for element_value in element_items.iter() {
            value_visitor(nphp_ext_api::nphp_runtime::php_object::HeldValue::Value(
                element_value,
            ));
        }
        true
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        Some(Rc::new(FixedArrayPayload {
            element_cell: RefCell::new(self.element_cell.borrow().clone()),
            resize_target: Cell::new(-1),
        }))
    }

    fn has_properties_handler(&self) -> bool {
        true
    }

    fn collect_shown_element_items(&self) -> Vec<(ArrayKey, PhpValue)> {
        self.element_cell
            .borrow()
            .iter()
            .enumerate()
            .map(|(element_index, element_value)| {
                (ArrayKey::Int(element_index as i64), element_value.clone())
            })
            .collect()
    }

    /// `$fa[] = ...` is an error; any other write goes through
    /// `offsetGet()`/`offsetSet()` (PHP 8.5 copies the element, so
    /// `$fa[0][] = 1` has no effect).
    fn update_element(
        &self,
        element_key: Option<&PhpValue>,
        _diagnostic_items: &mut Vec<RuntimeDiagnostic>,
        _element_update: &mut dyn FnMut(&mut PhpValue),
    ) -> Option<Result<(), ElementError>> {
        element_key.is_none().then(|| {
            Err(ElementError {
                class_name: "Error",
                error_message: "[] operator not supported for SplFixedArray".to_string(),
            })
        })
    }

    fn create_iteration_payload(
        &self,
        object_handle: &ObjectHandle,
    ) -> Option<Rc<dyn ObjectPayload>> {
        Some(InternalIteratorPayload::create_payload(Box::new(
            FixedArrayCursor {
                array_object: object_handle.clone(),
                cursor_index: 0,
            },
        )))
    }
}

fn create_fixed_array_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(FixedArrayPayload {
        element_cell: RefCell::new(Vec::new()),
        resize_target: Cell::new(-1),
    })
}

fn create_range_error() -> ElementError {
    ElementError {
        class_name: "OutOfBoundsException",
        error_message: "Index invalid or out of range".to_string(),
    }
}

fn convert_element_error(element_error: ElementError) -> NativeError {
    NativeError::create_throw(element_error.class_name, element_error.error_message)
}

/// An offset as php-src's `spl_offset_convert_to_ulong()` reads it: an
/// int, a canonical integer string, a float (truncated, deprecated with a
/// fraction) or a bool; `None` for a negative one (never in range).
fn convert_offset(
    offset_value: &PhpValue,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<Option<usize>, ElementError> {
    let element_offset = match offset_value.resolve_reference() {
        PhpValue::Int(int_offset) => int_offset,
        PhpValue::Bool(bool_offset) => i64::from(bool_offset),
        PhpValue::Float(float_offset) => {
            if float_offset.is_finite() && check_float_fits_int(float_offset) {
                let int_offset = float_offset as i64;
                if int_offset as f64 != float_offset {
                    diagnostic_items.push(RuntimeDiagnostic::create_deprecation(format!(
                        "Implicit conversion from float {} to int loses precision",
                        format_float(float_offset, -1)
                    )));
                }
                int_offset
            } else {
                nphp_ext_api::nphp_runtime::value_conversion::convert_float_to_int(
                    float_offset,
                    diagnostic_items,
                )
            }
        }
        PhpValue::String(string_offset) => {
            match ArrayKey::create_from_string(string_offset.clone()) {
                ArrayKey::Int(int_offset) => int_offset,
                ArrayKey::String(_) => return Err(create_offset_type_error(offset_value)),
            }
        }
        _ => return Err(create_offset_type_error(offset_value)),
    };
    Ok(usize::try_from(element_offset).ok())
}

/// php-src's `zend_illegal_container_offset()` for `SplFixedArray`.
fn create_offset_type_error(offset_value: &PhpValue) -> ElementError {
    let type_name = match offset_value.resolve_reference() {
        PhpValue::Object(object_handle) => object_handle.get_display_class_name(),
        other_value => other_value.get_type_name().to_string(),
    };
    ElementError {
        class_name: "TypeError",
        error_message: format!("Cannot access offset of type {type_name} on SplFixedArray"),
    }
}

fn read_fixed_array_payload(
    object_handle: &ObjectHandle,
) -> Result<Rc<dyn ObjectPayload>, NativeError> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<FixedArrayPayload>())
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

/// Runs `payload_action` on an object's fixed array data.
fn with_array_payload<ResultType>(
    array_object: &ObjectHandle,
    payload_action: impl FnOnce(&FixedArrayPayload) -> ResultType,
) -> Result<ResultType, NativeError> {
    let native_payload = read_fixed_array_payload(array_object)?;
    let array_payload = native_payload
        .as_any()
        .downcast_ref::<FixedArrayPayload>()
        .expect("read_fixed_array_payload keeps only fixed array payloads");
    Ok(payload_action(array_payload))
}

/// Whether `setSize()` is destroying elements: the array must not be
/// set up again meanwhile (php-src's `spl_fixedarray_resize_in_progress`).
fn is_resize_running(array_object: &ObjectHandle) -> Result<bool, NativeError> {
    with_array_payload(array_object, |array_payload| {
        array_payload.resize_target.get() >= 0
    })
}

/// Drops elements one by one, each destructor running before the next
/// element goes, as php-src's `zval_ptr_dtor()` loop does. Every element
/// goes; the first exception is returned.
fn drop_elements_in_order(
    native_context: &mut dyn NativeContext,
    dropped_items: impl Iterator<Item = PhpValue>,
) -> Result<(), NativeError> {
    let mut first_error = None;
    for dropped_value in dropped_items {
        drop(dropped_value);
        if let Err(native_error) = native_context.run_released_destructors()
            && first_error.is_none()
        {
            first_error = Some(native_error);
        }
    }
    match first_error {
        Some(native_error) => Err(native_error),
        None => Ok(()),
    }
}

/// php-src's `spl_fixedarray_resize()`.
fn resize_fixed_array(
    native_context: &mut dyn NativeContext,
    array_object: &ObjectHandle,
    new_size: usize,
) -> Result<(), NativeError> {
    let (current_size, resize_target) = with_array_payload(array_object, |array_payload| {
        (
            array_payload.element_cell.borrow().len(),
            array_payload.resize_target.get(),
        )
    })?;
    if new_size == current_size {
        return Ok(());
    }
    if resize_target >= 0 {
        // A destructor of the running resize: it applies this size later.
        with_array_payload(array_object, |array_payload| {
            array_payload.resize_target.set(new_size as i64)
        })?;
        return Ok(());
    }
    if current_size == 0 {
        return with_elements(array_object, |element_items| {
            element_items.resize(new_size, PhpValue::Null)
        });
    }
    with_array_payload(array_object, |array_payload| {
        array_payload.resize_target.set(new_size as i64)
    })?;
    let drop_result = if new_size == 0 {
        // Emptied first, then destroyed from the last element.
        let dropped_items = with_elements(array_object, std::mem::take)?;
        drop_elements_in_order(native_context, dropped_items.into_iter().rev())
    } else if new_size > current_size {
        with_elements(array_object, |element_items| {
            element_items.resize(new_size, PhpValue::Null)
        })?;
        Ok(())
    } else {
        let dropped_items = with_elements(array_object, |element_items| {
            element_items.split_off(new_size)
        })?;
        drop_elements_in_order(native_context, dropped_items.into_iter())
    };
    let resize_target = with_array_payload(array_object, |array_payload| {
        array_payload.resize_target.replace(-1)
    })?;
    drop_result?;
    if resize_target >= 0 && resize_target as usize != new_size {
        return resize_fixed_array(native_context, array_object, resize_target as usize);
    }
    Ok(())
}

/// Runs `array_action` on an object's elements.
fn with_elements<ResultType>(
    array_object: &ObjectHandle,
    array_action: impl FnOnce(&mut Vec<PhpValue>) -> ResultType,
) -> Result<ResultType, NativeError> {
    let native_payload = read_fixed_array_payload(array_object)?;
    let array_payload = native_payload
        .as_any()
        .downcast_ref::<FixedArrayPayload>()
        .expect("read_fixed_array_payload keeps only fixed array payloads");
    let mut element_items = array_payload.element_cell.borrow_mut();
    Ok(array_action(&mut element_items))
}

fn with_this_elements<ResultType>(
    native_context: &mut dyn NativeContext,
    array_action: impl FnOnce(&mut Vec<PhpValue>) -> ResultType,
) -> Result<ResultType, NativeError> {
    let array_object = read_this_object(native_context)?;
    with_elements(&array_object, array_action)
}

/// A size argument, which must not be negative.
fn read_size_argument(native_context: &mut dyn NativeContext) -> Result<usize, NativeError> {
    let array_size = native_context.read_int_argument(0);
    usize::try_from(array_size).map_err(|_| {
        native_context.create_argument_error(
            "ValueError",
            1,
            "size",
            "must be greater than or equal to 0",
        )
    })
}

/// The element index an offset argument names, with PHP's errors.
fn read_index_argument(
    native_context: &mut dyn NativeContext,
) -> Result<Option<usize>, NativeError> {
    let offset_value = native_context.read_argument(0);
    let mut diagnostic_items = Vec::new();
    let offset_result = convert_offset(&offset_value, &mut diagnostic_items);
    native_context.report_diagnostic_items(diagnostic_items);
    offset_result.map_err(convert_element_error)
}

/// `new SplFixedArray($size = 0)`: a second call changes nothing.
fn run_fixed_array_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let array_size = read_size_argument(native_context)?;
    if is_resize_running(&read_this_object(native_context)?)? {
        return Ok(PhpValue::Null);
    }
    with_this_elements(native_context, |element_items| {
        if element_items.is_empty() {
            element_items.resize(array_size, PhpValue::Null);
        }
    })?;
    Ok(PhpValue::Null)
}

/// `__wakeup()`: an object unserialized from properties takes them as its
/// elements.
fn run_fixed_array_wakeup(native_context: &mut dyn NativeContext) -> NativeResult {
    let array_object = read_this_object(native_context)?;
    let property_table = array_object.get_property_table();
    let is_empty = with_elements(&array_object, |element_items| element_items.is_empty())?;
    if is_empty && !is_resize_running(&array_object)? {
        with_elements(&array_object, |element_items| {
            for (_, property_value) in property_table.iterate_entry_items() {
                element_items.push(property_value.resolve_reference());
            }
        })?;
        array_object
            .update_property_table(|property_table| *property_table = PhpArray::create_empty());
    }
    Ok(PhpValue::Null)
}

/// `__serialize()`: the elements, then the properties by name.
fn run_fixed_array_magic_serialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let array_object = read_this_object(native_context)?;
    let mut serialized_array = PhpArray::create_empty();
    with_elements(&array_object, |element_items| {
        for element_value in element_items.iter() {
            let _ = serialized_array.push_value(element_value.clone());
        }
    })?;
    for (property_key, property_value) in array_object.get_property_table().iterate_entry_items() {
        if let ArrayKey::String(_) = property_key {
            serialized_array.set_value(property_key, property_value.clone());
        }
    }
    Ok(PhpValue::Array(serialized_array))
}

/// `__unserialize($data)`: int keys are elements, string keys
/// properties; an array that already has elements is left as it is.
fn run_fixed_array_magic_unserialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let array_object = read_this_object(native_context)?;
    let serialized_array = native_context.read_array_argument(0);
    let is_empty = with_elements(&array_object, |element_items| element_items.is_empty())?;
    if !is_empty || is_resize_running(&array_object)? {
        return Ok(PhpValue::Null);
    }
    let mut member_array = PhpArray::create_empty();
    with_elements(&array_object, |element_items| {
        for (entry_key, entry_value) in serialized_array.iterate_entry_items() {
            match entry_key {
                ArrayKey::Int(_) => element_items.push(entry_value.resolve_reference()),
                string_key => member_array.set_value(string_key, entry_value.clone()),
            }
        }
    })?;
    native_context.load_object_properties(&array_object, &member_array)?;
    Ok(PhpValue::Null)
}

/// `count()` and `getSize()`.
fn run_fixed_array_count(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(with_this_elements(
        native_context,
        |element_items| element_items.len() as i64,
    )?))
}

/// `toArray()` and `jsonSerialize()`.
fn run_fixed_array_to_array(native_context: &mut dyn NativeContext) -> NativeResult {
    with_this_elements(native_context, |element_items| {
        let mut element_array = PhpArray::create_empty();
        for element_value in element_items.iter() {
            let _ = element_array.push_value(element_value.clone());
        }
        PhpValue::Array(element_array)
    })
}

/// `SplFixedArray::fromArray($array, $preserveKeys = true)`: always a
/// `SplFixedArray`, sized by the largest key when keys are kept.
fn run_fixed_array_from_array(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let does_preserve_keys = native_context.read_bool_argument(1);
    let mut element_items = Vec::new();
    if does_preserve_keys && source_array.get_length() > 0 {
        let mut largest_index = 0;
        for (source_key, _) in source_array.iterate_entry_items() {
            match source_key {
                ArrayKey::Int(int_key) if int_key >= 0 => {
                    largest_index = largest_index.max(int_key)
                }
                _ => {
                    return Err(NativeError::create_throw(
                        "InvalidArgumentException",
                        "array must contain only positive integer keys",
                    ));
                }
            }
        }
        let Some(array_size) = largest_index.checked_add(1) else {
            return Err(NativeError::create_throw(
                "InvalidArgumentException",
                "integer overflow detected",
            ));
        };
        element_items.resize(array_size as usize, PhpValue::Null);
        for (source_key, source_value) in source_array.iterate_entry_items() {
            if let ArrayKey::Int(int_key) = source_key {
                element_items[int_key as usize] = source_value.resolve_reference();
            }
        }
    } else {
        for (_, source_value) in source_array.iterate_entry_items() {
            element_items.push(source_value.resolve_reference());
        }
    }
    let array_object = native_context.create_object("SplFixedArray", Vec::new())?;
    with_elements(&array_object, |object_items| *object_items = element_items)?;
    Ok(PhpValue::Object(array_object))
}

/// `setSize($size)`: drops elements past the size or adds nulls.
fn run_fixed_array_set_size(native_context: &mut dyn NativeContext) -> NativeResult {
    let array_size = read_size_argument(native_context)?;
    let array_object = read_this_object(native_context)?;
    resize_fixed_array(native_context, &array_object, array_size)?;
    Ok(PhpValue::Bool(true))
}

/// `offsetExists($index)`: in range and not null.
fn run_fixed_array_offset_exists(native_context: &mut dyn NativeContext) -> NativeResult {
    let element_index = read_index_argument(native_context)?;
    Ok(PhpValue::Bool(with_this_elements(
        native_context,
        |element_items| {
            element_index
                .and_then(|element_index| element_items.get(element_index))
                .is_some_and(|element_value| {
                    !matches!(element_value.resolve_reference(), PhpValue::Null)
                })
        },
    )?))
}

fn run_fixed_array_offset_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let element_index = read_index_argument(native_context)?;
    with_this_elements(native_context, |element_items| {
        element_index
            .and_then(|element_index| element_items.get(element_index))
            .map(PhpValue::resolve_reference)
    })?
    .ok_or_else(|| convert_element_error(create_range_error()))
}

fn run_fixed_array_offset_set(native_context: &mut dyn NativeContext) -> NativeResult {
    let element_index = read_index_argument(native_context)?;
    let new_value = native_context.read_argument(1).resolve_reference();
    let old_value = with_this_elements(native_context, |element_items| {
        element_index
            .and_then(|element_index| element_items.get_mut(element_index))
            .map(|element_value| std::mem::replace(element_value, new_value))
    })?
    .ok_or_else(|| convert_element_error(create_range_error()))?;
    drop(old_value);
    native_context.run_released_destructors()?;
    Ok(PhpValue::Null)
}

/// `offsetUnset($index)`: the element becomes null.
fn run_fixed_array_offset_unset(native_context: &mut dyn NativeContext) -> NativeResult {
    let element_index = read_index_argument(native_context)?;
    let old_value = with_this_elements(native_context, |element_items| {
        element_index
            .and_then(|element_index| element_items.get_mut(element_index))
            .map(std::mem::take)
    })?
    .ok_or_else(|| convert_element_error(create_range_error()))?;
    drop(old_value);
    native_context.run_released_destructors()?;
    Ok(PhpValue::Null)
}

/// `getIterator()`: an `InternalIterator` over the elements.
fn run_fixed_array_get_iterator(native_context: &mut dyn NativeContext) -> NativeResult {
    let array_object = read_this_object(native_context)?;
    let iterator_object = create_internal_iterator(
        native_context,
        Box::new(FixedArrayCursor {
            array_object,
            cursor_index: 0,
        }),
    )?;
    Ok(PhpValue::Object(iterator_object))
}

/// Iterates a `SplFixedArray` by index, as php-src's iterator does: the
/// current element is read when asked, so changes show.
struct FixedArrayCursor {
    array_object: ObjectHandle,
    cursor_index: usize,
}

impl IterationCursor for FixedArrayCursor {
    fn rewind_cursor(&mut self, _: &mut dyn NativeContext) -> Result<(), NativeError> {
        self.cursor_index = 0;
        Ok(())
    }

    fn is_cursor_valid(&mut self, _: &mut dyn NativeContext) -> Result<bool, NativeError> {
        with_elements(&self.array_object, |element_items| {
            self.cursor_index < element_items.len()
        })
    }

    fn read_cursor_value(&mut self, _: &mut dyn NativeContext) -> NativeResult {
        with_elements(&self.array_object, |element_items| {
            element_items
                .get(self.cursor_index)
                .map(PhpValue::resolve_reference)
        })?
        .ok_or_else(|| convert_element_error(create_range_error()))
    }

    fn read_cursor_key(&mut self, _: &mut dyn NativeContext) -> NativeResult {
        Ok(PhpValue::Int(self.cursor_index as i64))
    }

    fn move_cursor_forward(&mut self, _: &mut dyn NativeContext) -> Result<(), NativeError> {
        self.cursor_index += 1;
        Ok(())
    }
}
