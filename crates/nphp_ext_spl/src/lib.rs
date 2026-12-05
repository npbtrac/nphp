//! PHP's `SPL` extension.
//!
//! So far: the class functions (`class_implements()`, `class_parents()`,
//! `class_uses()`), the iterator functions (`iterator_to_array()`,
//! `iterator_count()`, `iterator_apply()`), `spl_object_id()` and
//! `spl_object_hash()`, the interfaces `RecursiveIterator`,
//! `OuterIterator`, `SeekableIterator`, `SplObserver` and `SplSubject`,
//! the data structures, and the iterator classes (`IteratorIterator` and
//! the other wrappers, `RecursiveIteratorIterator`,
//! `RecursiveTreeIterator`, `RegexIterator`, `MultipleIterator`), and the
//! file classes (`SplFileInfo` and the directory iterators), each in its
//! own module.
//!
//! The engine runs the rest of what PHP puts in SPL itself: the
//! `spl_autoload_*()` functions and the SPL exception classes.

mod array_object;
mod directory_iterator;
mod doubly_linked_list;
mod dual_iterator;
mod file_info;
mod file_object;
mod fixed_array;
mod heap;
mod inner_cursor;
mod object_storage;
mod recursive_iterator;
mod regex_iterator;

use nphp_ext_api::{
    ArrayKey, ClassRelation, ExtensionModule, NativeClass, NativeContext, NativeContextShortcut,
    NativeError, NativeHandler, NativeResult, ObjectHandle, PhpArray, PhpString, PhpValue,
};

/// The `SPL` extension.
pub static SPL_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "SPL",
    extension_version: "8.5.13",
    stub_source: include_str!("spl.stub.php"),
    function_items: SPL_FUNCTION_ITEMS,
    method_items: &SPL_METHOD_ITEMS,
    class_items: &SPL_CLASS_ITEMS,
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// The method handlers of every SPL class module.
const METHOD_PART_ITEMS: &[&[(&str, &str, NativeHandler)]] = &[
    doubly_linked_list::LIST_METHOD_ITEMS,
    heap::HEAP_METHOD_ITEMS,
    fixed_array::FIXED_ARRAY_METHOD_ITEMS,
    object_storage::STORAGE_METHOD_ITEMS,
    array_object::ARRAY_METHOD_ITEMS,
    dual_iterator::DUAL_METHOD_ITEMS,
    recursive_iterator::RECURSIVE_METHOD_ITEMS,
    regex_iterator::REGEX_METHOD_ITEMS,
    object_storage::MULTIPLE_METHOD_ITEMS,
    file_info::FILE_INFO_METHOD_ITEMS,
    file_object::FILE_OBJECT_METHOD_ITEMS,
    directory_iterator::DIRECTORY_METHOD_ITEMS,
];

const SPL_METHOD_ITEMS: [(&str, &str, NativeHandler); count_part_items(METHOD_PART_ITEMS)] =
    join_part_items(METHOD_PART_ITEMS);

/// The classes whose objects carry Rust data, from every SPL class module.
const CLASS_PART_ITEMS: &[&[NativeClass]] = &[
    doubly_linked_list::LIST_CLASS_ITEMS,
    heap::HEAP_CLASS_ITEMS,
    fixed_array::FIXED_ARRAY_CLASS_ITEMS,
    object_storage::STORAGE_CLASS_ITEMS,
    array_object::ARRAY_CLASS_ITEMS,
    dual_iterator::DUAL_CLASS_ITEMS,
    recursive_iterator::RECURSIVE_CLASS_ITEMS,
    object_storage::MULTIPLE_CLASS_ITEMS,
    file_info::FILE_INFO_CLASS_ITEMS,
];

const SPL_CLASS_ITEMS: [NativeClass; count_part_items(CLASS_PART_ITEMS)] =
    join_part_items(CLASS_PART_ITEMS);

/// How many items the parts hold together.
const fn count_part_items<ItemType>(part_items: &[&[ItemType]]) -> usize {
    let mut item_count = 0;
    let mut part_index = 0;
    while part_index < part_items.len() {
        item_count += part_items[part_index].len();
        part_index += 1;
    }
    item_count
}

/// The parts' items in one array, so each class module keeps its own
/// list.
const fn join_part_items<ItemType: Copy, const ITEM_COUNT: usize>(
    part_items: &[&[ItemType]],
) -> [ItemType; ITEM_COUNT] {
    let mut joined_items = [part_items[0][0]; ITEM_COUNT];
    let mut joined_index = 0;
    let mut part_index = 0;
    while part_index < part_items.len() {
        let mut item_index = 0;
        while item_index < part_items[part_index].len() {
            joined_items[joined_index] = part_items[part_index][item_index];
            joined_index += 1;
            item_index += 1;
        }
        part_index += 1;
    }
    joined_items
}

/// `$this`, for a method.
pub(crate) fn read_this_object(
    native_context: &mut dyn NativeContext,
) -> Result<ObjectHandle, NativeError> {
    native_context
        .get_this_object()
        .ok_or_else(|| NativeError::create_throw("Error", "Using $this when not in object context"))
}

/// A property table as `__serialize()` returns it (php-src's
/// `zend_proptable_to_symtable()`): numeric string keys become ints.
pub(crate) fn convert_property_table_keys(property_table: &PhpArray) -> PhpArray {
    let mut symbol_table = PhpArray::create_empty();
    for (property_key, property_value) in property_table.iterate_entry_items() {
        let array_key = match property_key {
            ArrayKey::String(key_text) => ArrayKey::create_from_string(key_text),
            int_key => int_key,
        };
        symbol_table.set_value(array_key, property_value.clone());
    }
    symbol_table
}

const SPL_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("class_implements", run_class_implements),
    ("class_parents", run_class_parents),
    ("class_uses", run_class_uses),
    ("spl_object_hash", run_spl_object_hash),
    ("spl_object_id", run_spl_object_id),
    ("iterator_apply", run_iterator_apply),
    ("iterator_count", run_iterator_count),
    ("iterator_to_array", run_iterator_to_array),
];

/// `class_implements($object_or_class, $autoload = true)`.
fn run_class_implements(native_context: &mut dyn NativeContext) -> NativeResult {
    list_class_relation(native_context, |class_relation| {
        class_relation.interface_name_items
    })
}

/// `class_parents($object_or_class, $autoload = true)`.
fn run_class_parents(native_context: &mut dyn NativeContext) -> NativeResult {
    list_class_relation(native_context, |class_relation| {
        class_relation.parent_name_items
    })
}

/// `class_uses($object_or_class, $autoload = true)`.
fn run_class_uses(native_context: &mut dyn NativeContext) -> NativeResult {
    list_class_relation(native_context, |class_relation| {
        class_relation.trait_name_items
    })
}

/// The names a class is related to, as `[name => name]`, for an object or
/// a class name (autoloaded unless `$autoload` is false). A class that
/// doesn't exist warns and gives false.
fn list_class_relation(
    native_context: &mut dyn NativeContext,
    select_name_items: fn(ClassRelation) -> Vec<PhpString>,
) -> NativeResult {
    let class_name = match native_context.read_argument(0) {
        PhpValue::Object(object_handle) => object_handle.get_class_name(),
        PhpValue::String(given_name) => {
            let can_autoload = native_context.read_bool_argument(1);
            let given_text = given_name.convert_to_lossy_text();
            match native_context.find_class_name(&given_text, can_autoload) {
                Some(declared_name) => declared_name,
                None => {
                    let load_text = if can_autoload {
                        " and could not be loaded"
                    } else {
                        ""
                    };
                    native_context
                        .report_warning(&format!("Class {given_text} does not exist{load_text}"));
                    return Ok(PhpValue::Bool(false));
                }
            }
        }
        other_value => {
            return Err(native_context.create_argument_error(
                "TypeError",
                1,
                "object_or_class",
                &format!(
                    "must be of type object|string, {} given",
                    other_value.get_type_name()
                ),
            ));
        }
    };
    let class_relation = native_context
        .get_engine_inspector()
        .find_class_relation(&class_name.convert_to_lossy_text())
        .unwrap_or_default();
    let mut name_array = PhpArray::create_empty();
    for related_name in select_name_items(class_relation) {
        name_array.set_value(
            nphp_ext_api::ArrayKey::String(related_name.clone()),
            PhpValue::String(related_name),
        );
    }
    Ok(PhpValue::Array(name_array))
}

/// `spl_object_id($object)`: the object's handle number, as `var_dump()`
/// shows it.
fn run_spl_object_id(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(i64::from(
        read_object_argument(native_context).get_object_id(),
    )))
}

/// `spl_object_hash($object)`: the handle number in 16 hex digits, then
/// 16 zeros, as PHP 8.1 and later write it.
fn run_spl_object_hash(native_context: &mut dyn NativeContext) -> NativeResult {
    let object_id = read_object_argument(native_context).get_object_id();
    Ok(PhpValue::from(
        format!("{object_id:016x}0000000000000000").as_str(),
    ))
}

/// `iterator_to_array($iterator, $preserve_keys = true)`.
fn run_iterator_to_array(native_context: &mut dyn NativeContext) -> NativeResult {
    let does_preserve_keys = native_context.read_bool_argument(1);
    let iterator_object = match native_context.read_argument(0) {
        PhpValue::Array(source_array) => {
            if does_preserve_keys {
                return Ok(PhpValue::Array(source_array));
            }
            let mut value_array = PhpArray::create_empty();
            for (_, element_value) in source_array.iterate_entry_items() {
                let _ = value_array.push_value(element_value.resolve_reference());
            }
            return Ok(PhpValue::Array(value_array));
        }
        PhpValue::Object(object_handle) => object_handle,
        _ => return Ok(PhpValue::Array(PhpArray::create_empty())),
    };
    let mut result_array = PhpArray::create_empty();
    walk_iterator(
        native_context,
        &iterator_object,
        |native_context, iterator_object| {
            let element_value = native_context
                .call_method(iterator_object, "current", Vec::new())?
                .resolve_reference();
            if !does_preserve_keys {
                let _ = result_array.push_value(element_value);
                return Ok(true);
            }
            let key_value = native_context
                .call_method(iterator_object, "key", Vec::new())?
                .resolve_reference();
            let array_key = native_context.convert_to_array_key(&key_value)?;
            result_array.set_value(array_key, element_value);
            Ok(true)
        },
    )?;
    Ok(PhpValue::Array(result_array))
}

/// `iterator_count($iterator)`: how many elements, without reading them.
fn run_iterator_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let iterator_object = match native_context.read_argument(0) {
        PhpValue::Array(source_array) => {
            return Ok(PhpValue::Int(source_array.get_length() as i64));
        }
        PhpValue::Object(object_handle) => object_handle,
        _ => return Ok(PhpValue::Int(0)),
    };
    let mut element_count = 0;
    walk_iterator(native_context, &iterator_object, |_, _| {
        element_count += 1;
        Ok(true)
    })?;
    Ok(PhpValue::Int(element_count))
}

/// `iterator_apply($iterator, $callback, $args = null)`: calls the
/// callback with `$args` for each element until it returns something
/// false; the number of calls.
fn run_iterator_apply(native_context: &mut dyn NativeContext) -> NativeResult {
    let PhpValue::Object(iterator_object) = native_context.read_argument(0) else {
        return Ok(PhpValue::Int(0));
    };
    let callback_value = native_context.read_argument(1);
    let argument_items: Vec<PhpValue> = match native_context.read_argument(2) {
        PhpValue::Array(argument_array) => argument_array
            .iterate_entry_items()
            .map(|(_, argument_value)| argument_value.resolve_reference())
            .collect(),
        _ => Vec::new(),
    };
    let mut call_count = 0;
    walk_iterator(native_context, &iterator_object, |native_context, _| {
        call_count += 1;
        let callback_result = native_context.call_value(&callback_value, argument_items.clone())?;
        Ok(native_context.convert_to_bool(&callback_result))
    })?;
    Ok(PhpValue::Int(call_count))
}

/// Runs `visit_element` for each element of a `Traversable`, as PHP's
/// `spl_iterator_apply()` does: `rewind()`, then `valid()`, the visit and
/// `next()` until `valid()` is false or the visit returns false.
fn walk_iterator(
    native_context: &mut dyn NativeContext,
    traversable_object: &ObjectHandle,
    mut visit_element: impl FnMut(&mut dyn NativeContext, &ObjectHandle) -> Result<bool, NativeError>,
) -> Result<(), NativeError> {
    let iterator_object = native_context.resolve_iterator(traversable_object)?;
    native_context.call_method(&iterator_object, "rewind", Vec::new())?;
    loop {
        let valid_value = native_context.call_method(&iterator_object, "valid", Vec::new())?;
        if !native_context.convert_to_bool(&valid_value) {
            return Ok(());
        }
        if !visit_element(native_context, &iterator_object)? {
            return Ok(());
        }
        native_context.call_method(&iterator_object, "next", Vec::new())?;
    }
}

/// An `object` parameter's value.
fn read_object_argument(native_context: &dyn NativeContext) -> ObjectHandle {
    match native_context.read_argument(0) {
        PhpValue::Object(object_handle) => object_handle,
        _ => unreachable!("the parameter is declared `object`"),
    }
}

#[cfg(test)]
mod tests {
    use super::SPL_FUNCTION_ITEMS;

    #[test]
    fn test_every_handler_is_declared_in_the_stub() {
        let stub_source = include_str!("spl.stub.php");
        for (function_name, _) in SPL_FUNCTION_ITEMS {
            assert!(
                stub_source.contains(&format!("function {function_name}(")),
                "{function_name} is not in spl.stub.php"
            );
        }
    }
}
