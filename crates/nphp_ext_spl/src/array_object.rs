//! `ArrayObject`, `ArrayIterator` and `RecursiveArrayIterator`, ported
//! from php-src's `ext/spl/spl_array.c`.
//!
//! The storage is an array the object owns, another `ArrayObject` or
//! `ArrayIterator` whose storage it shares (`getIterator()` gives an
//! iterator over the object's own array), or a plain object's properties
//! (deprecated in PHP 8.5). `$ao['a']['b'] = 1` and `$ao[] = 1` change
//! the storage in place, as php-src's dimension handlers do. An iterator
//! keeps a position in the storage, as php-src's hash iterator does: an
//! owned array keeps the holes of removed elements, so positions stay
//! valid.
//!
//! With `ARRAY_AS_PROPS`, `$ao->p` for a property the object doesn't
//! have reads, writes, checks and unsets `$ao['p']` (the engine asks
//! `has_element_properties()`).
//!
//! Not yet: `$ao->p[] = 1` and `$ao->p .= 'x'` changing the element in
//! place with `ARRAY_AS_PROPS`, and the `Serializable` `unserialize()`.

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::nphp_runtime::float_format::format_float;
use nphp_ext_api::nphp_runtime::php_object::ElementError;
use nphp_ext_api::nphp_runtime::value_conversion::check_float_fits_int;
use nphp_ext_api::{
    ArrayKey, InternalIteratorPayload, IterationCursor, NativeClass, NativeContext,
    NativeContextShortcut, NativeError, NativeHandler, NativeResult, ObjectHandle, ObjectPayload,
    PhpArray, PhpReference, PhpString, PhpValue, RuntimeDiagnostic,
};

use crate::{convert_property_table_keys, read_this_object};

/// `ArrayObject::STD_PROP_LIST`.
const STD_PROP_LIST_FLAG: i64 = 1;
/// `ArrayObject::ARRAY_AS_PROPS`.
const ARRAY_AS_PROPS_FLAG: i64 = 2;
/// `RecursiveArrayIterator::CHILD_ARRAYS_ONLY`.
const CHILD_ARRAYS_ONLY_FLAG: i64 = 4;
/// The flags a user sets (php-src's `SPL_ARRAY_CLONE_MASK` without the
/// internal ones).
const USER_FLAG_MASK: i64 = 0xFFFF;
/// How deep storages may refer to other storages.
const MAX_STORAGE_DEPTH: usize = 64;

pub(crate) const ARRAY_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: "ArrayObject",
        create_payload: Some(create_object_payload),
    },
    NativeClass {
        class_name: "ArrayIterator",
        create_payload: Some(create_iterator_payload),
    },
];

pub(crate) const ARRAY_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("ArrayObject", "__construct", run_array_object_construct),
    ("ArrayObject", "offsetExists", run_array_offset_exists),
    ("ArrayObject", "offsetGet", run_array_offset_get),
    ("ArrayObject", "offsetSet", run_array_offset_set),
    ("ArrayObject", "append", run_array_append),
    ("ArrayObject", "offsetUnset", run_array_offset_unset),
    ("ArrayObject", "getArrayCopy", run_array_get_copy),
    ("ArrayObject", "count", run_array_count),
    ("ArrayObject", "getFlags", run_array_get_flags),
    ("ArrayObject", "setFlags", run_array_set_flags),
    ("ArrayObject", "asort", run_array_asort),
    ("ArrayObject", "ksort", run_array_ksort),
    ("ArrayObject", "uasort", run_array_uasort),
    ("ArrayObject", "uksort", run_array_uksort),
    ("ArrayObject", "natsort", run_array_natsort),
    ("ArrayObject", "natcasesort", run_array_natcasesort),
    ("ArrayObject", "serialize", run_array_serialize),
    ("ArrayObject", "__serialize", run_array_magic_serialize),
    ("ArrayObject", "__unserialize", run_array_magic_unserialize),
    ("ArrayObject", "__debugInfo", run_array_debug_info),
    ("ArrayObject", "getIterator", run_array_object_get_iterator),
    ("ArrayObject", "exchangeArray", run_array_object_exchange),
    (
        "ArrayObject",
        "setIteratorClass",
        run_array_object_set_iterator_class,
    ),
    (
        "ArrayObject",
        "getIteratorClass",
        run_array_object_get_iterator_class,
    ),
    ("ArrayIterator", "__construct", run_array_iterator_construct),
    ("ArrayIterator", "offsetExists", run_array_offset_exists),
    ("ArrayIterator", "offsetGet", run_array_offset_get),
    ("ArrayIterator", "offsetSet", run_array_offset_set),
    ("ArrayIterator", "append", run_array_append),
    ("ArrayIterator", "offsetUnset", run_array_offset_unset),
    ("ArrayIterator", "getArrayCopy", run_array_get_copy),
    ("ArrayIterator", "count", run_array_count),
    ("ArrayIterator", "getFlags", run_array_get_flags),
    ("ArrayIterator", "setFlags", run_array_set_flags),
    ("ArrayIterator", "asort", run_array_asort),
    ("ArrayIterator", "ksort", run_array_ksort),
    ("ArrayIterator", "uasort", run_array_uasort),
    ("ArrayIterator", "uksort", run_array_uksort),
    ("ArrayIterator", "natsort", run_array_natsort),
    ("ArrayIterator", "natcasesort", run_array_natcasesort),
    ("ArrayIterator", "serialize", run_array_serialize),
    ("ArrayIterator", "__serialize", run_array_magic_serialize),
    (
        "ArrayIterator",
        "__unserialize",
        run_array_magic_unserialize,
    ),
    ("ArrayIterator", "__debugInfo", run_array_debug_info),
    ("ArrayIterator", "rewind", run_array_iterator_rewind),
    ("ArrayIterator", "current", run_array_iterator_current),
    ("ArrayIterator", "key", run_array_iterator_key),
    ("ArrayIterator", "next", run_array_iterator_next),
    ("ArrayIterator", "valid", run_array_iterator_valid),
    ("ArrayIterator", "seek", run_array_iterator_seek),
    (
        "RecursiveArrayIterator",
        "hasChildren",
        run_recursive_has_children,
    ),
    (
        "RecursiveArrayIterator",
        "getChildren",
        run_recursive_get_children,
    ),
];

/// Where the elements are.
#[derive(Clone)]
enum ArrayBacking {
    /// An array the object owns.
    OwnArray(PhpArray),
    /// Another `ArrayObject` or `ArrayIterator`, whose storage this one
    /// shares (php-src's `SPL_ARRAY_USE_OTHER`).
    OtherStorage(ObjectHandle),
    /// A plain object's properties.
    ObjectProperties(ObjectHandle),
}

struct ArrayState {
    array_backing: ArrayBacking,
    array_flags: i64,
    /// `ArrayObject::getIterator()`'s class.
    iterator_class: PhpString,
    /// The iteration position in the storage; `None` until first used.
    cursor_slot: Option<usize>,
    /// Sorts running on this storage: changes are refused meanwhile.
    sort_depth: u32,
    is_iterator: bool,
}

/// The Rust data of an `ArrayObject` or `ArrayIterator` object.
struct ArrayPayload {
    array_state: RefCell<ArrayState>,
}

fn make_array_payload(is_iterator: bool) -> Rc<dyn ObjectPayload> {
    let mut own_array = PhpArray::create_empty();
    own_array.begin_iteration();
    Rc::new(ArrayPayload {
        array_state: RefCell::new(ArrayState {
            array_backing: ArrayBacking::OwnArray(own_array),
            array_flags: 0,
            iterator_class: PhpString::from("ArrayIterator"),
            cursor_slot: None,
            sort_depth: 0,
            is_iterator,
        }),
    })
}

fn create_object_payload() -> Rc<dyn ObjectPayload> {
    make_array_payload(false)
}

fn create_iterator_payload() -> Rc<dyn ObjectPayload> {
    make_array_payload(true)
}

fn read_array_payload(object_handle: &ObjectHandle) -> Option<Rc<dyn ObjectPayload>> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<ArrayPayload>())
}

fn downcast_payload(native_payload: &Rc<dyn ObjectPayload>) -> &ArrayPayload {
    native_payload
        .as_any()
        .downcast_ref::<ArrayPayload>()
        .expect("read_array_payload keeps only array payloads")
}

impl ArrayPayload {
    /// Runs `table_action` on the elements wherever they are, with
    /// whether they are an object's properties.
    fn with_table<ResultType>(
        &self,
        table_action: impl FnOnce(&mut PhpArray, bool) -> ResultType,
    ) -> ResultType {
        self.with_table_at(0, table_action)
    }

    fn with_table_at<ResultType>(
        &self,
        storage_depth: usize,
        table_action: impl FnOnce(&mut PhpArray, bool) -> ResultType,
    ) -> ResultType {
        let mut array_state = self.array_state.borrow_mut();
        match &mut array_state.array_backing {
            ArrayBacking::OwnArray(own_array) => table_action(own_array, false),
            ArrayBacking::OtherStorage(other_object) => {
                let other_object = other_object.clone();
                drop(array_state);
                match read_array_payload(&other_object) {
                    Some(other_payload) if storage_depth < MAX_STORAGE_DEPTH => {
                        downcast_payload(&other_payload)
                            .with_table_at(storage_depth + 1, table_action)
                    }
                    _ => table_action(&mut PhpArray::create_empty(), false),
                }
            }
            ArrayBacking::ObjectProperties(backing_object) => {
                let backing_object = backing_object.clone();
                drop(array_state);
                backing_object
                    .update_property_table(|property_table| table_action(property_table, true))
            }
        }
    }

    /// Whether a sort runs on this storage or the one it shares.
    fn is_sorting(&self) -> bool {
        let array_state = self.array_state.borrow();
        if array_state.sort_depth > 0 {
            return true;
        }
        match &array_state.array_backing {
            ArrayBacking::OtherStorage(other_object) => read_array_payload(other_object)
                .is_some_and(|other_payload| downcast_payload(&other_payload).is_sorting()),
            _ => false,
        }
    }

    fn check_not_sorting(&self) -> Result<(), ElementError> {
        if self.is_sorting() {
            return Err(ElementError {
                class_name: "Error",
                error_message: "Modification of ArrayObject during sorting is prohibited"
                    .to_string(),
            });
        }
        Ok(())
    }

    /// The elements, with a removed property (a property table's mangled
    /// keys are kept, as `getArrayCopy()` gives them).
    fn copy_table(&self) -> PhpArray {
        self.with_table(|element_table, _| element_table.clone())
    }

    /// The iteration position: the first visible element at or after the
    /// stored one, made at the start the first time.
    fn find_cursor_entry(&self) -> Option<(usize, ArrayKey, PhpValue)> {
        let cursor_slot = self.array_state.borrow().cursor_slot.unwrap_or(0);
        self.with_table(|element_table, is_object| {
            let mut slot_position = element_table.find_next_position(cursor_slot)?;
            loop {
                let (entry_key, entry_value) =
                    element_table.get_entry_at_position(slot_position)?;
                if !is_object || !is_hidden_key(&entry_key) {
                    return Some((slot_position, entry_key, entry_value.resolve_reference()));
                }
                slot_position = element_table.find_next_position(slot_position + 1)?;
            }
        })
    }

    /// Rewinds to the first visible element; with none, the cursor stays
    /// at the start, so an element appended later is current (php-src's
    /// position past the last used slot).
    fn rewind_cursor(&self) {
        self.array_state.borrow_mut().cursor_slot = Some(0);
        let visible_slot = self
            .find_cursor_entry()
            .map(|(slot_position, _, _)| slot_position);
        self.array_state.borrow_mut().cursor_slot = visible_slot.or(Some(0));
    }

    fn move_cursor_forward(&self) {
        let Some((slot_position, _, _)) = self.find_cursor_entry() else {
            return;
        };
        self.array_state.borrow_mut().cursor_slot = Some(slot_position + 1);
        let visible_slot = self
            .find_cursor_entry()
            .map(|(slot_position, _, _)| slot_position);
        // Past the end, an element appended later is current, as in PHP.
        self.array_state.borrow_mut().cursor_slot = visible_slot.or(Some(slot_position + 1));
    }
}

/// A protected or private property's key (`\0*\0name`), which an
/// object-backed storage skips.
fn is_hidden_key(entry_key: &ArrayKey) -> bool {
    matches!(entry_key, ArrayKey::String(key_text) if key_text.get_byte_slice().first() == Some(&0))
}

/// An offset as php-src's `get_hash_key()` reads it; property tables use
/// string keys.
fn convert_offset(
    offset_value: &PhpValue,
    is_object: bool,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<ArrayKey, String> {
    let array_key = match offset_value.resolve_reference() {
        PhpValue::Null => {
            diagnostic_items.push(RuntimeDiagnostic::create_deprecation(
                "Using null as an array offset is deprecated, use an empty string instead",
            ));
            ArrayKey::String(PhpString::create_empty())
        }
        PhpValue::String(string_offset) => ArrayKey::create_from_string(string_offset),
        PhpValue::Int(int_offset) => ArrayKey::Int(int_offset),
        PhpValue::Bool(bool_offset) => ArrayKey::Int(i64::from(bool_offset)),
        PhpValue::Float(float_offset) => {
            if float_offset.is_finite() && check_float_fits_int(float_offset) {
                let int_offset = float_offset as i64;
                if int_offset as f64 != float_offset {
                    diagnostic_items.push(RuntimeDiagnostic::create_deprecation(format!(
                        "Implicit conversion from float {} to int loses precision",
                        format_float(float_offset, -1)
                    )));
                }
                ArrayKey::Int(int_offset)
            } else {
                ArrayKey::Int(
                    nphp_ext_api::nphp_runtime::value_conversion::convert_float_to_int(
                        float_offset,
                        diagnostic_items,
                    ),
                )
            }
        }
        PhpValue::Object(object_handle) => return Err(object_handle.get_display_class_name()),
        other_value => return Err(other_value.get_type_name().to_string()),
    };
    Ok(match array_key {
        ArrayKey::Int(int_key) if is_object => {
            ArrayKey::String(PhpString::from(int_key.to_string().as_str()))
        }
        array_key => array_key,
    })
}

fn create_offset_error(type_name: &str, class_name: &str) -> ElementError {
    ElementError {
        class_name: "TypeError",
        error_message: format!("Cannot access offset of type {type_name} on {class_name}"),
    }
}

/// "Undefined array key ..." as PHP writes it.
fn make_undefined_key_warning(array_key: &ArrayKey) -> RuntimeDiagnostic {
    RuntimeDiagnostic::create_warning(match array_key {
        ArrayKey::Int(int_key) => format!("Undefined array key {int_key}"),
        ArrayKey::String(key_text) => format!(
            "Undefined array key \"{}\"",
            key_text.convert_to_lossy_text()
        ),
    })
}

impl ObjectPayload for ArrayPayload {
    /// The array or object it works on (php-src's `spl_array_get_gc`).
    fn visit_held_values(
        &self,
        value_visitor: &mut dyn FnMut(nphp_ext_api::nphp_runtime::php_object::HeldValue<'_>),
    ) -> bool {
        use nphp_ext_api::nphp_runtime::php_object::HeldValue;
        let Ok(array_state) = self.array_state.try_borrow() else {
            return false;
        };
        match &array_state.array_backing {
            ArrayBacking::OwnArray(own_array) => value_visitor(HeldValue::Array(own_array)),
            ArrayBacking::OtherStorage(object_handle)
            | ArrayBacking::ObjectProperties(object_handle) => {
                value_visitor(HeldValue::Object(object_handle))
            }
        }
        true
    }

    fn take_owned_values(&self) -> Vec<PhpValue> {
        let mut array_state = self.array_state.borrow_mut();
        let old_backing = std::mem::replace(
            &mut array_state.array_backing,
            ArrayBacking::OwnArray(PhpArray::create_empty()),
        );
        match old_backing {
            ArrayBacking::OwnArray(own_array) => vec![PhpValue::Array(own_array)],
            ArrayBacking::OtherStorage(object_handle)
            | ArrayBacking::ObjectProperties(object_handle) => {
                vec![PhpValue::Object(object_handle)]
            }
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    /// A clone owns a copy of the elements (php-src gives an
    /// `ArrayIterator` clone the original as its storage; here it gets a
    /// copy too).
    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        let mut own_array = self.copy_table();
        own_array.begin_iteration();
        let array_state = self.array_state.borrow();
        Some(Rc::new(ArrayPayload {
            array_state: RefCell::new(ArrayState {
                array_backing: ArrayBacking::OwnArray(own_array),
                array_flags: array_state.array_flags,
                iterator_class: array_state.iterator_class.clone(),
                cursor_slot: None,
                sort_depth: 0,
                is_iterator: array_state.is_iterator,
            }),
        }))
    }

    fn has_element_properties(&self) -> bool {
        self.array_state.borrow().array_flags & ARRAY_AS_PROPS_FLAG != 0
    }

    /// `(array)`, `var_export()` and `json_encode()` read the storage,
    /// unless `STD_PROP_LIST` is set.
    fn collect_shown_element_items(&self) -> Vec<(ArrayKey, PhpValue)> {
        if self.array_state.borrow().array_flags & STD_PROP_LIST_FLAG != 0 {
            return Vec::new();
        }
        self.with_table(|element_table, is_object| {
            element_table
                .iterate_entry_items()
                .filter(|(entry_key, _)| !is_object || !is_hidden_key(entry_key))
                .map(|(entry_key, entry_value)| (entry_key, entry_value.resolve_reference()))
                .collect()
        })
    }

    fn update_element(
        &self,
        element_key: Option<&PhpValue>,
        diagnostic_items: &mut Vec<RuntimeDiagnostic>,
        element_update: &mut dyn FnMut(&mut PhpValue),
    ) -> Option<Result<(), ElementError>> {
        if let Err(element_error) = self.check_not_sorting() {
            return Some(Err(element_error));
        }
        Some(self.with_table(|element_table, is_object| {
            let array_key = match element_key {
                None => {
                    let next_index = element_table.push_value(PhpValue::Null).map_err(|_| ElementError {
                        class_name: "Error",
                        error_message: "Cannot add element to the array as the next element is already occupied".to_string(),
                    })?;
                    ArrayKey::Int(next_index)
                }
                Some(element_key) => convert_offset(element_key, is_object, diagnostic_items)
                    .map_err(|type_name| create_offset_error(&type_name, "ArrayObject"))?,
            };
            if !element_table.contains_key(&array_key) {
                element_table.set_value(array_key.clone(), PhpValue::Null);
            }
            let element_value = element_table
                .get_value_mut(&array_key)
                .expect("the element exists: it was found or just added");
            match element_value {
                PhpValue::Reference(element_reference) => {
                    let element_reference = element_reference.clone();
                    element_reference.update_value(|inner_value| element_update(inner_value));
                }
                element_value => element_update(element_value),
            }
            Ok(())
        }))
    }

    /// `foreach` over an `ArrayIterator` goes through an engine iterator
    /// (php-src's `spl_array_get_iterator()`) that uses the object's own
    /// position and its methods, overridden ones too.
    fn create_iteration_payload(
        &self,
        object_handle: &ObjectHandle,
    ) -> Option<Rc<dyn ObjectPayload>> {
        if !self.array_state.borrow().is_iterator {
            return None;
        }
        Some(InternalIteratorPayload::create_payload(Box::new(
            MethodCursor {
                iterator_object: object_handle.clone(),
            },
        )))
    }

    fn read_element(
        &self,
        element_key: &PhpValue,
        diagnostic_items: &mut Vec<RuntimeDiagnostic>,
    ) -> Option<Result<Option<PhpValue>, ElementError>> {
        Some(self.with_table(|element_table, is_object| {
            let array_key =
                convert_offset(element_key, is_object, diagnostic_items).map_err(|type_name| {
                    ElementError {
                        class_name: "TypeError",
                        error_message: format!(
                            "Cannot access offset of type {type_name} in isset or empty"
                        ),
                    }
                })?;
            Ok(element_table
                .get_value(&array_key)
                .map(PhpValue::resolve_reference))
        }))
    }
}

/// Iterates an `ArrayIterator` through its own methods.
struct MethodCursor {
    iterator_object: ObjectHandle,
}

impl IterationCursor for MethodCursor {
    fn rewind_cursor(&mut self, native_context: &mut dyn NativeContext) -> Result<(), NativeError> {
        native_context.call_method(&self.iterator_object, "rewind", Vec::new())?;
        Ok(())
    }

    fn is_cursor_valid(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<bool, NativeError> {
        let valid_value = native_context.call_method(&self.iterator_object, "valid", Vec::new())?;
        Ok(native_context.convert_to_bool(&valid_value))
    }

    fn read_cursor_value(&mut self, native_context: &mut dyn NativeContext) -> NativeResult {
        native_context.call_method(&self.iterator_object, "current", Vec::new())
    }

    fn read_cursor_key(&mut self, native_context: &mut dyn NativeContext) -> NativeResult {
        native_context.call_method(&self.iterator_object, "key", Vec::new())
    }

    fn move_cursor_forward(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        native_context.call_method(&self.iterator_object, "next", Vec::new())?;
        Ok(())
    }
}

/// `$this` and its array data.
fn read_this_array(
    native_context: &mut dyn NativeContext,
) -> Result<(ObjectHandle, Rc<dyn ObjectPayload>), NativeError> {
    let this_object = read_this_object(native_context)?;
    let native_payload = read_array_payload(&this_object).ok_or_else(|| {
        NativeError::create_throw(
            "Error",
            format!(
                "{} object is not initialized",
                this_object.get_display_class_name()
            ),
        )
    })?;
    Ok((this_object, native_payload))
}

fn convert_element_error(element_error: ElementError) -> NativeError {
    NativeError::create_throw(element_error.class_name, element_error.error_message)
}

/// How an offset is used, for PHP's illegal offset message.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OffsetUse {
    Access,
    Check,
    Unset,
}

/// Converts an offset argument, reporting what the conversion warns
/// about; `Err` for an illegal offset type, with php-src's
/// `zend_illegal_container_offset()` message.
fn read_offset_key(
    native_context: &mut dyn NativeContext,
    this_object: &ObjectHandle,
    array_payload: &ArrayPayload,
    offset_value: &PhpValue,
    offset_use: OffsetUse,
) -> Result<ArrayKey, NativeError> {
    let is_object = array_payload.with_table(|_, is_object| is_object);
    let mut diagnostic_items = Vec::new();
    let key_result = convert_offset(offset_value, is_object, &mut diagnostic_items);
    native_context.report_diagnostic_items(diagnostic_items);
    key_result.map_err(|type_name| {
        let class_name = this_object.get_display_class_name();
        NativeError::create_type_error(match offset_use {
            OffsetUse::Access => {
                format!("Cannot access offset of type {type_name} on {class_name}")
            }
            OffsetUse::Check => {
                format!("Cannot access offset of type {type_name} in isset or empty")
            }
            OffsetUse::Unset => format!("Cannot unset offset of type {type_name} on {class_name}"),
        })
    })
}

/// Sets the storage from an array or object (php-src's
/// `spl_array_set_array()`).
fn set_backing(
    native_context: &mut dyn NativeContext,
    this_object: &ObjectHandle,
    array_payload: &ArrayPayload,
    backing_value: PhpValue,
    array_flags: Option<i64>,
) -> Result<(), NativeError> {
    array_payload
        .check_not_sorting()
        .map_err(convert_element_error)?;
    let is_iterator = array_payload.array_state.borrow().is_iterator;
    let new_backing = match backing_value.resolve_reference() {
        PhpValue::Array(mut source_array) => {
            source_array.begin_iteration();
            ArrayBacking::OwnArray(source_array)
        }
        PhpValue::Object(backing_object) => {
            native_context.report_deprecation(&format!(
                "Using an object as a backing array for {} is deprecated, as it allows violating class constraints and invariants",
                if is_iterator { "ArrayIterator" } else { "ArrayObject" }
            ));
            if native_context
                .is_enum_class(&backing_object.get_class_name().convert_to_lossy_text())
            {
                return Err(NativeError::create_throw(
                    "InvalidArgumentException",
                    format!(
                        "Enums are not compatible with {}",
                        this_object.get_display_class_name()
                    ),
                ));
            }
            if backing_object
                .get_native_payload()
                .is_some_and(|native_payload| native_payload.has_properties_handler())
            {
                return Err(NativeError::create_throw(
                    "InvalidArgumentException",
                    format!(
                        "Overloaded object of type {} is not compatible with {}",
                        backing_object.get_display_class_name(),
                        this_object.get_display_class_name()
                    ),
                ));
            }
            if read_array_payload(&backing_object).is_some() {
                ArrayBacking::OtherStorage(backing_object)
            } else {
                ArrayBacking::ObjectProperties(backing_object)
            }
        }
        _ => ArrayBacking::OwnArray(PhpArray::create_empty()),
    };
    let old_backing = {
        let mut array_state = array_payload.array_state.borrow_mut();
        if let Some(array_flags) = array_flags {
            array_state.array_flags = array_flags & USER_FLAG_MASK;
        }
        array_state.cursor_slot = None;
        std::mem::replace(&mut array_state.array_backing, new_backing)
    };
    drop(old_backing);
    Ok(())
}

/// `new ArrayObject($array = [], $flags = 0, $iteratorClass = ArrayIterator::class)`.
fn run_array_object_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    if native_context.get_argument_count() == 0 {
        return Ok(PhpValue::Null);
    }
    let (this_object, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    if native_context.get_argument_count() > 2 {
        let iterator_class = native_context.read_string_argument(2);
        array_payload.array_state.borrow_mut().iterator_class = iterator_class;
    }
    let array_flags = native_context.read_int_argument(1);
    let backing_value = native_context.read_argument(0);
    set_backing(
        native_context,
        &this_object,
        array_payload,
        backing_value,
        Some(array_flags),
    )?;
    Ok(PhpValue::Null)
}

/// `new ArrayIterator($array = [], $flags = 0)`.
fn run_array_iterator_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    if native_context.get_argument_count() == 0 {
        return Ok(PhpValue::Null);
    }
    let (this_object, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    let array_flags = native_context.read_int_argument(1);
    let backing_value = native_context.read_argument(0);
    set_backing(
        native_context,
        &this_object,
        array_payload,
        backing_value,
        Some(array_flags),
    )?;
    Ok(PhpValue::Null)
}

/// `offsetExists($key)`: true even when the value is null.
fn run_array_offset_exists(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    let offset_value = native_context.read_argument(0);
    let array_key = read_offset_key(
        native_context,
        &this_object,
        array_payload,
        &offset_value,
        OffsetUse::Check,
    )?;
    Ok(PhpValue::Bool(array_payload.with_table(
        |element_table, _| element_table.contains_key(&array_key),
    )))
}

/// `offsetGet($key)`, warning "Undefined array key" when missing.
fn run_array_offset_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    let offset_value = native_context.read_argument(0);
    let array_key = read_offset_key(
        native_context,
        &this_object,
        array_payload,
        &offset_value,
        OffsetUse::Access,
    )?;
    let element_value = array_payload.with_table(|element_table, _| {
        element_table
            .get_value(&array_key)
            .map(PhpValue::resolve_reference)
    });
    match element_value {
        Some(element_value) => Ok(element_value),
        None => {
            native_context.report_diagnostic_items(vec![make_undefined_key_warning(&array_key)]);
            Ok(PhpValue::Null)
        }
    }
}

/// `offsetSet($key, $value)`: a null key appends.
fn run_array_offset_set(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    array_payload
        .check_not_sorting()
        .map_err(convert_element_error)?;
    let offset_value = native_context.read_argument(0).resolve_reference();
    let new_value = native_context.read_argument(1).resolve_reference();
    if matches!(offset_value, PhpValue::Null) {
        array_payload
            .with_table(|element_table, _| element_table.push_value(new_value))
            .ok();
        return Ok(PhpValue::Null);
    }
    let array_key = read_offset_key(
        native_context,
        &this_object,
        array_payload,
        &offset_value,
        OffsetUse::Access,
    )?;
    let old_value = array_payload.with_table(|element_table, _| {
        match element_table.get_value_mut(&array_key) {
            Some(element_value) => Some(std::mem::replace(element_value, new_value)),
            None => {
                element_table.set_value(array_key, new_value);
                None
            }
        }
    });
    drop(old_value);
    Ok(PhpValue::Null)
}

/// `append($value)`: refused for an object's properties.
fn run_array_append(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    if array_payload.with_table(|_, is_object| is_object) {
        return Err(NativeError::create_throw(
            "Error",
            format!(
                "Cannot append properties to objects, use {}::offsetSet() instead",
                this_object.get_display_class_name()
            ),
        ));
    }
    array_payload
        .check_not_sorting()
        .map_err(convert_element_error)?;
    let new_value = native_context.read_argument(0).resolve_reference();
    array_payload
        .with_table(|element_table, _| element_table.push_value(new_value))
        .ok();
    Ok(PhpValue::Null)
}

fn run_array_offset_unset(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    array_payload
        .check_not_sorting()
        .map_err(convert_element_error)?;
    let offset_value = native_context.read_argument(0);
    let array_key = read_offset_key(
        native_context,
        &this_object,
        array_payload,
        &offset_value,
        OffsetUse::Unset,
    )?;
    let removed_value =
        array_payload.with_table(|element_table, _| element_table.remove_value(&array_key));
    drop(removed_value);
    Ok(PhpValue::Null)
}

fn run_array_get_copy(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_array(native_context)?;
    let mut copied_array = downcast_payload(&native_payload).copy_table();
    copied_array.end_iteration();
    Ok(PhpValue::Array(copied_array))
}

/// `count()`: an object's public properties only.
fn run_array_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_array(native_context)?;
    Ok(PhpValue::Int(downcast_payload(&native_payload).with_table(
        |element_table, is_object| {
            element_table
                .iterate_entry_items()
                .filter(|(entry_key, entry_value)| {
                    !is_object
                        || (!is_hidden_key(entry_key)
                            && !matches!(entry_value, PhpValue::Uninitialized))
                })
                .count() as i64
        },
    )))
}

fn run_array_get_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_array(native_context)?;
    Ok(PhpValue::Int(
        downcast_payload(&native_payload)
            .array_state
            .borrow()
            .array_flags,
    ))
}

fn run_array_set_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_array(native_context)?;
    let array_flags = native_context.read_int_argument(0);
    downcast_payload(&native_payload)
        .array_state
        .borrow_mut()
        .array_flags = array_flags & USER_FLAG_MASK;
    Ok(PhpValue::Null)
}

/// Runs a sort function on the storage, as php-src's
/// `spl_array_method()` does: the elements go to the function by
/// reference, and the storage can't change until it returns.
fn run_storage_sort(
    native_context: &mut dyn NativeContext,
    function_name: &str,
    extra_argument: Option<PhpValue>,
) -> NativeResult {
    let (_, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    let sorted_reference =
        PhpReference::create_reference(PhpValue::Array(array_payload.copy_table()));
    let mut argument_items = vec![PhpValue::Reference(sorted_reference.clone())];
    argument_items.extend(extra_argument);
    array_payload.array_state.borrow_mut().sort_depth += 1;
    let sort_result = native_context.call_value(&PhpValue::from(function_name), argument_items);
    array_payload.array_state.borrow_mut().sort_depth -= 1;
    if let PhpValue::Array(mut sorted_array) = sorted_reference.get_value() {
        let old_table = array_payload.with_table(|element_table, _| {
            sorted_array.begin_iteration();
            std::mem::replace(element_table, sorted_array)
        });
        drop(old_table);
    }
    sort_result
}

fn run_array_asort(native_context: &mut dyn NativeContext) -> NativeResult {
    let sort_flags = native_context.read_argument(0);
    run_storage_sort(native_context, "asort", Some(sort_flags))
}

fn run_array_ksort(native_context: &mut dyn NativeContext) -> NativeResult {
    let sort_flags = native_context.read_argument(0);
    run_storage_sort(native_context, "ksort", Some(sort_flags))
}

fn run_array_uasort(native_context: &mut dyn NativeContext) -> NativeResult {
    let sort_callback = native_context.read_argument(0);
    run_storage_sort(native_context, "uasort", Some(sort_callback))
}

fn run_array_uksort(native_context: &mut dyn NativeContext) -> NativeResult {
    let sort_callback = native_context.read_argument(0);
    run_storage_sort(native_context, "uksort", Some(sort_callback))
}

fn run_array_natsort(native_context: &mut dyn NativeContext) -> NativeResult {
    run_storage_sort(native_context, "natsort", None)
}

fn run_array_natcasesort(native_context: &mut dyn NativeContext) -> NativeResult {
    run_storage_sort(native_context, "natcasesort", None)
}

/// The storage as `__serialize()` and `__debugInfo()` show it: the array,
/// or the object whose storage or properties are used.
fn read_storage_value(array_payload: &ArrayPayload) -> PhpValue {
    match &array_payload.array_state.borrow().array_backing {
        ArrayBacking::OwnArray(own_array) => {
            let mut shown_array = own_array.clone();
            shown_array.end_iteration();
            PhpValue::Array(shown_array)
        }
        ArrayBacking::OtherStorage(object_handle)
        | ArrayBacking::ObjectProperties(object_handle) => PhpValue::Object(object_handle.clone()),
    }
}

/// `serialize()` (the `Serializable` form): `x:i:<flags>;<storage>;m:<properties>`.
fn run_array_serialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    let array_flags = array_payload.array_state.borrow().array_flags;
    let serialize_function = PhpValue::from("serialize");
    let mut serialized_bytes = format!("x:i:{array_flags};").into_bytes();
    for (serialized_value, separator_text) in [
        (read_storage_value(array_payload), ";m:"),
        (PhpValue::Array(this_object.get_property_table()), ""),
    ] {
        if let PhpValue::String(serialized_text) =
            native_context.call_value(&serialize_function, vec![serialized_value])?
        {
            serialized_bytes.extend_from_slice(serialized_text.get_byte_slice());
        }
        serialized_bytes.extend_from_slice(separator_text.as_bytes());
    }
    Ok(PhpValue::String(PhpString::from(
        serialized_bytes.as_slice(),
    )))
}

/// `__serialize()`: `[flags, storage, properties, iterator class or null]`.
fn run_array_magic_serialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    let (array_flags, iterator_class) = {
        let array_state = array_payload.array_state.borrow();
        (array_state.array_flags, array_state.iterator_class.clone())
    };
    let mut serialized_array = PhpArray::create_empty();
    let _ = serialized_array.push_value(PhpValue::Int(array_flags));
    let _ = serialized_array.push_value(read_storage_value(array_payload));
    let _ = serialized_array.push_value(PhpValue::Array(convert_property_table_keys(
        &this_object.get_property_table(),
    )));
    let _ = serialized_array.push_value(
        if iterator_class
            .get_byte_slice()
            .eq_ignore_ascii_case(b"ArrayIterator")
        {
            PhpValue::Null
        } else {
            PhpValue::String(iterator_class)
        },
    );
    Ok(PhpValue::Array(serialized_array))
}

/// `__unserialize($data)`.
fn run_array_magic_unserialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    let serialized_array = native_context.read_array_argument(0);
    let read_entry = |entry_index: i64| {
        serialized_array
            .get_value(&ArrayKey::Int(entry_index))
            .map(PhpValue::resolve_reference)
    };
    let iterator_class = read_entry(3);
    let (
        Some(PhpValue::Int(array_flags)),
        Some(storage_value),
        Some(PhpValue::Array(member_array)),
    ) = (read_entry(0), read_entry(1), read_entry(2))
    else {
        return Err(NativeError::create_throw(
            "UnexpectedValueException",
            "Incomplete or ill-typed serialization data",
        ));
    };
    if !matches!(
        iterator_class,
        None | Some(PhpValue::Null) | Some(PhpValue::String(_))
    ) {
        return Err(NativeError::create_throw(
            "UnexpectedValueException",
            "Incomplete or ill-typed serialization data",
        ));
    }
    if !matches!(storage_value, PhpValue::Array(_) | PhpValue::Object(_)) {
        return Err(NativeError::create_throw(
            "InvalidArgumentException",
            "Passed variable is not an array or object",
        ));
    }
    set_backing(
        native_context,
        &this_object,
        array_payload,
        storage_value,
        Some(array_flags),
    )?;
    native_context.load_object_properties(&this_object, &member_array)?;
    if let Some(PhpValue::String(class_name)) = iterator_class {
        let class_text = class_name.convert_to_lossy_text();
        let Some(declared_name) = native_context.find_class_name(&class_text, true) else {
            return Err(NativeError::create_throw(
                "UnexpectedValueException",
                format!(
                    "Cannot deserialize ArrayObject with iterator class '{class_text}'; no such class exists"
                ),
            ));
        };
        let implements_iterator = native_context
            .get_engine_inspector()
            .find_class_relation(&declared_name.convert_to_lossy_text())
            .is_some_and(|class_relation| {
                class_relation
                    .interface_name_items
                    .iter()
                    .any(|interface_name| {
                        interface_name
                            .get_byte_slice()
                            .eq_ignore_ascii_case(b"Iterator")
                    })
            });
        if !implements_iterator {
            return Err(NativeError::create_throw(
                "UnexpectedValueException",
                format!(
                    "Cannot deserialize ArrayObject with iterator class '{class_text}'; this class does not implement the Iterator interface"
                ),
            ));
        }
        array_payload.array_state.borrow_mut().iterator_class = declared_name;
    }
    Ok(PhpValue::Null)
}

/// `__debugInfo()`: the properties, then the private `storage`.
fn run_array_debug_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    let scope_class = if array_payload.array_state.borrow().is_iterator {
        "ArrayIterator"
    } else {
        "ArrayObject"
    };
    let mut debug_array = this_object.get_property_table();
    debug_array.set_value(
        ArrayKey::String(PhpString::from(
            format!("\0{scope_class}\0storage").as_str(),
        )),
        read_storage_value(array_payload),
    );
    Ok(PhpValue::Array(debug_array))
}

/// `getIterator()`: a new object of the iterator class over this
/// object's storage.
fn run_array_object_get_iterator(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_array(native_context)?;
    let (iterator_class, array_flags) = {
        let array_state = downcast_payload(&native_payload).array_state.borrow();
        (array_state.iterator_class.clone(), array_state.array_flags)
    };
    let iterator_object =
        native_context.create_bare_object(&iterator_class.convert_to_lossy_text())?;
    if let Some(iterator_payload) = read_array_payload(&iterator_object) {
        let mut iterator_state = downcast_payload(&iterator_payload).array_state.borrow_mut();
        iterator_state.array_backing = ArrayBacking::OtherStorage(this_object);
        iterator_state.array_flags = array_flags;
    }
    Ok(PhpValue::Object(iterator_object))
}

/// `exchangeArray($array)`: the old elements.
fn run_array_object_exchange(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    array_payload
        .check_not_sorting()
        .map_err(convert_element_error)?;
    let mut old_array = array_payload.copy_table();
    old_array.end_iteration();
    let backing_value = native_context.read_argument(0);
    set_backing(
        native_context,
        &this_object,
        array_payload,
        backing_value,
        None,
    )?;
    Ok(PhpValue::Array(old_array))
}

fn run_array_object_set_iterator_class(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_array(native_context)?;
    let iterator_class = native_context.read_string_argument(0);
    let class_text = iterator_class.convert_to_lossy_text();
    // The class must be `ArrayIterator` or a subclass.
    let declared_name = native_context
        .find_class_name(&class_text, true)
        .filter(|declared_name| {
            let declared_text = declared_name.convert_to_lossy_text();
            declared_text.eq_ignore_ascii_case("ArrayIterator")
                || native_context
                    .get_engine_inspector()
                    .find_class_relation(&declared_text)
                    .is_some_and(|class_relation| {
                        class_relation.parent_name_items.iter().any(|parent_name| {
                            parent_name
                                .get_byte_slice()
                                .eq_ignore_ascii_case(b"ArrayIterator")
                        })
                    })
        })
        .ok_or_else(|| {
            native_context.create_argument_error(
                "TypeError",
                1,
                "iteratorClass",
                &format!("must be a class name derived from ArrayIterator, {class_text} given"),
            )
        })?;
    downcast_payload(&native_payload)
        .array_state
        .borrow_mut()
        .iterator_class = declared_name;
    Ok(PhpValue::Null)
}

fn run_array_object_get_iterator_class(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_array(native_context)?;
    Ok(PhpValue::String(
        downcast_payload(&native_payload)
            .array_state
            .borrow()
            .iterator_class
            .clone(),
    ))
}

fn run_array_iterator_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_array(native_context)?;
    downcast_payload(&native_payload).rewind_cursor();
    Ok(PhpValue::Null)
}

fn run_array_iterator_valid(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_array(native_context)?;
    Ok(PhpValue::Bool(
        downcast_payload(&native_payload)
            .find_cursor_entry()
            .is_some(),
    ))
}

fn run_array_iterator_current(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_array(native_context)?;
    Ok(downcast_payload(&native_payload)
        .find_cursor_entry()
        .map_or(PhpValue::Null, |(_, _, entry_value)| entry_value))
}

fn run_array_iterator_key(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_array(native_context)?;
    Ok(downcast_payload(&native_payload)
        .find_cursor_entry()
        .map_or(PhpValue::Null, |(_, entry_key, _)| match entry_key {
            ArrayKey::Int(int_key) => PhpValue::Int(int_key),
            ArrayKey::String(key_text) => PhpValue::String(key_text),
        }))
}

fn run_array_iterator_next(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_array(native_context)?;
    downcast_payload(&native_payload).move_cursor_forward();
    Ok(PhpValue::Null)
}

/// `seek($offset)`: rewinds, then moves forward `$offset` times.
fn run_array_iterator_seek(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    let seek_position = native_context.read_int_argument(0);
    if seek_position >= 0 {
        array_payload.rewind_cursor();
        for _ in 0..seek_position {
            if array_payload.find_cursor_entry().is_none() {
                break;
            }
            array_payload.move_cursor_forward();
        }
        if array_payload.find_cursor_entry().is_some() {
            return Ok(PhpValue::Null);
        }
    }
    Err(NativeError::create_throw(
        "OutOfBoundsException",
        format!("Seek position {seek_position} is out of range"),
    ))
}

/// `hasChildren()`: whether the current element is an array (or an
/// object, unless `CHILD_ARRAYS_ONLY`).
fn run_recursive_has_children(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    let array_flags = array_payload.array_state.borrow().array_flags;
    Ok(PhpValue::Bool(match array_payload.find_cursor_entry() {
        Some((_, _, PhpValue::Array(_))) => true,
        Some((_, _, PhpValue::Object(_))) => array_flags & CHILD_ARRAYS_ONLY_FLAG == 0,
        _ => false,
    }))
}

/// `getChildren()`: an iterator of the same class over the current
/// element (the element itself when it already is one).
fn run_recursive_get_children(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_array(native_context)?;
    let array_payload = downcast_payload(&native_payload);
    let array_flags = array_payload.array_state.borrow().array_flags;
    let Some((_, _, entry_value)) = array_payload.find_cursor_entry() else {
        return Ok(PhpValue::Null);
    };
    let this_class = this_object.get_class_name().convert_to_lossy_text();
    if let PhpValue::Object(entry_object) = &entry_value {
        if array_flags & CHILD_ARRAYS_ONLY_FLAG != 0 {
            return Ok(PhpValue::Null);
        }
        if native_context.is_instance_of(entry_object, &this_class) {
            return Ok(entry_value);
        }
    }
    Ok(PhpValue::Object(native_context.create_object(
        &this_class,
        vec![entry_value, PhpValue::Int(array_flags)],
    )?))
}
