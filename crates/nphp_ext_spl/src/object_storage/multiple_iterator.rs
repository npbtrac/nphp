//! `MultipleIterator`, ported from php-src's `ext/spl/spl_observer.c`:
//! iterates several iterators at once. As in php-src, the iterators are
//! kept in a `SplObjectStorage` storage (with their info), which also
//! gives `var_dump()`, `clone` and `==`.
//!
//! Each method walks the storage with its shared position, so an
//! iterator that detaches itself from a callback leaves the walk as in
//! PHP.
//!
//! Not yet: `$multiple[$iterator] = $info` (php-src's `write_dimension`
//! handler attaches the iterator).

use nphp_ext_api::{
    ArrayKey, NativeClass, NativeContext, NativeError, NativeHandler, NativeResult, ObjectHandle,
    PhpArray, PhpValue,
};

use super::{
    StorageEntry, StorageKey, create_storage_payload, run_storage_debug_info, with_storage,
};
use crate::read_this_object;

/// `MultipleIterator::MIT_NEED_ALL`.
const NEED_ALL_FLAG: i64 = 1;
/// `MultipleIterator::MIT_KEYS_ASSOC`.
const KEYS_ASSOC_FLAG: i64 = 2;

pub(crate) const MULTIPLE_CLASS_ITEMS: &[NativeClass] = &[NativeClass {
    class_name: "MultipleIterator",
    create_payload: Some(create_storage_payload),
}];

pub(crate) const MULTIPLE_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("MultipleIterator", "__construct", run_multiple_construct),
    ("MultipleIterator", "getFlags", run_multiple_get_flags),
    ("MultipleIterator", "setFlags", run_multiple_set_flags),
    ("MultipleIterator", "attachIterator", run_multiple_attach),
    ("MultipleIterator", "detachIterator", run_multiple_detach),
    (
        "MultipleIterator",
        "containsIterator",
        run_multiple_contains,
    ),
    ("MultipleIterator", "countIterators", run_multiple_count),
    ("MultipleIterator", "rewind", run_multiple_rewind),
    ("MultipleIterator", "valid", run_multiple_valid),
    ("MultipleIterator", "key", run_multiple_key),
    ("MultipleIterator", "current", run_multiple_current),
    ("MultipleIterator", "next", run_multiple_next),
    ("MultipleIterator", "__debugInfo", run_storage_debug_info),
];

/// What `current()` or `key()` collects.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CollectKind {
    CurrentValue,
    CurrentKey,
}

fn read_flags(this_object: &ObjectHandle) -> Result<i64, NativeError> {
    with_storage(this_object, |storage_state| storage_state.iterator_flags)
}

/// An `Iterator` parameter.
fn read_iterator_argument(native_context: &dyn NativeContext) -> ObjectHandle {
    match native_context.read_argument(0) {
        PhpValue::Object(object_handle) => object_handle,
        _ => unreachable!("the parameter is declared `Iterator`"),
    }
}

/// `MultipleIterator::__construct(int $flags = MIT_NEED_ALL |
/// MIT_KEYS_NUMERIC)`.
fn run_multiple_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_object(native_context)?;
    let iterator_flags = match native_context.read_argument(0) {
        PhpValue::Int(iterator_flags) => iterator_flags,
        _ => NEED_ALL_FLAG,
    };
    with_storage(&this_object, |storage_state| {
        storage_state.iterator_flags = iterator_flags;
    })?;
    Ok(PhpValue::Null)
}

/// `MultipleIterator::getFlags()`.
fn run_multiple_get_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_object(native_context)?;
    Ok(PhpValue::Int(read_flags(&this_object)?))
}

/// `MultipleIterator::setFlags(int $flags)`.
fn run_multiple_set_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_object(native_context)?;
    let iterator_flags = match native_context.read_argument(0) {
        PhpValue::Int(iterator_flags) => iterator_flags,
        _ => 0,
    };
    with_storage(&this_object, |storage_state| {
        storage_state.iterator_flags = iterator_flags;
    })?;
    Ok(PhpValue::Null)
}

/// Whether two infos are identical (`===`) for the duplicate check.
fn is_same_info(left_info: &PhpValue, right_info: &PhpValue) -> bool {
    match (left_info, right_info) {
        (PhpValue::Int(left_int), PhpValue::Int(right_int)) => left_int == right_int,
        (PhpValue::String(left_text), PhpValue::String(right_text)) => {
            left_text.get_byte_slice() == right_text.get_byte_slice()
        }
        _ => false,
    }
}

/// `MultipleIterator::attachIterator(Iterator $iterator, string|int|null
/// $info = null)`: an info must not be another iterator's.
fn run_multiple_attach(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_object(native_context)?;
    let attached_iterator = read_iterator_argument(native_context);
    let entry_info = native_context.read_argument(1).resolve_reference();
    let is_duplicate = with_storage(&this_object, |storage_state| {
        if matches!(entry_info, PhpValue::Null) {
            return false;
        }
        let is_duplicate = storage_state
            .collect_entries()
            .iter()
            .any(|storage_entry| is_same_info(&entry_info, &storage_entry.entry_info));
        // php-src walks the storage with its shared position.
        storage_state.cursor_slot = storage_state.slot_items.len();
        is_duplicate
    })?;
    if is_duplicate {
        return Err(NativeError::create_throw(
            "InvalidArgumentException",
            "Key duplication error",
        ));
    }
    let entry_key = StorageKey::Handle(attached_iterator.get_object_id());
    let replaced_info = with_storage(&this_object, |storage_state| {
        storage_state.attach_entry(entry_key, attached_iterator, entry_info)
    })?;
    drop(replaced_info);
    Ok(PhpValue::Null)
}

/// `MultipleIterator::detachIterator(Iterator $iterator)`: also rewinds
/// the storage's position.
fn run_multiple_detach(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_object(native_context)?;
    let detached_iterator = read_iterator_argument(native_context);
    let removed_entry = with_storage(&this_object, |storage_state| {
        let removed_entry =
            storage_state.detach_entry(&StorageKey::Handle(detached_iterator.get_object_id()));
        storage_state.rewind_cursor();
        removed_entry
    })?;
    drop(removed_entry);
    Ok(PhpValue::Null)
}

/// `MultipleIterator::containsIterator(Iterator $iterator)`.
fn run_multiple_contains(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_object(native_context)?;
    let searched_iterator = read_iterator_argument(native_context);
    let entry_key = StorageKey::Handle(searched_iterator.get_object_id());
    Ok(PhpValue::Bool(with_storage(
        &this_object,
        |storage_state| storage_state.slot_map.contains_key(&entry_key),
    )?))
}

/// `MultipleIterator::countIterators()`.
fn run_multiple_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_object(native_context)?;
    Ok(PhpValue::Int(
        with_storage(&this_object, |storage_state| storage_state.count_entries())? as i64,
    ))
}

/// Runs `visit_entry` on each iterator, walking the storage with its
/// shared position (php-src's loops on `intern->pos`); stops at the
/// first error, or when `visit_entry` returns `Some`.
fn walk_storage_items<ResultType>(
    native_context: &mut dyn NativeContext,
    this_object: &ObjectHandle,
    mut visit_entry: impl FnMut(
        &mut dyn NativeContext,
        StorageEntry,
    ) -> Result<Option<ResultType>, NativeError>,
) -> Result<Option<ResultType>, NativeError> {
    with_storage(this_object, |storage_state| storage_state.rewind_cursor())?;
    loop {
        let Some(storage_entry) = with_storage(this_object, |storage_state| {
            storage_state.read_cursor_entry().cloned()
        })?
        else {
            return Ok(None);
        };
        if let Some(visit_result) = visit_entry(native_context, storage_entry)? {
            return Ok(Some(visit_result));
        }
        with_storage(this_object, |storage_state| {
            storage_state.move_cursor_forward()
        })?;
    }
}

/// Calls the same method on every iterator.
fn call_each_iterator(native_context: &mut dyn NativeContext, method_name: &str) -> NativeResult {
    let this_object = read_this_object(native_context)?;
    walk_storage_items::<()>(
        native_context,
        &this_object,
        |native_context, storage_entry| {
            native_context.call_method(&storage_entry.stored_object, method_name, Vec::new())?;
            Ok(None)
        },
    )?;
    Ok(PhpValue::Null)
}

/// `MultipleIterator::rewind()`.
fn run_multiple_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    call_each_iterator(native_context, "rewind")
}

/// `MultipleIterator::next()`.
fn run_multiple_next(native_context: &mut dyn NativeContext) -> NativeResult {
    call_each_iterator(native_context, "next")
}

/// Whether an iterator's `valid()` returned exactly true.
fn is_entry_valid(
    native_context: &mut dyn NativeContext,
    storage_entry: &StorageEntry,
) -> Result<bool, NativeError> {
    let valid_value =
        native_context.call_method(&storage_entry.stored_object, "valid", Vec::new())?;
    Ok(matches!(
        valid_value.resolve_reference(),
        PhpValue::Bool(true)
    ))
}

/// `MultipleIterator::valid()`: whether all iterators (`MIT_NEED_ALL`)
/// or any (`MIT_NEED_ANY`) are valid; false without iterators.
fn run_multiple_valid(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_object(native_context)?;
    if with_storage(&this_object, |storage_state| storage_state.count_entries())? == 0 {
        return Ok(PhpValue::Bool(false));
    }
    let is_expected_valid = read_flags(&this_object)? & NEED_ALL_FLAG != 0;
    let early_result = walk_storage_items(
        native_context,
        &this_object,
        |native_context, storage_entry| {
            let is_valid = is_entry_valid(native_context, &storage_entry)?;
            Ok((is_valid != is_expected_valid).then_some(!is_expected_valid))
        },
    )?;
    Ok(PhpValue::Bool(early_result.unwrap_or(is_expected_valid)))
}

/// `MultipleIterator::current()`.
fn run_multiple_current(native_context: &mut dyn NativeContext) -> NativeResult {
    collect_each_iterator(native_context, CollectKind::CurrentValue)
}

/// `MultipleIterator::key()`.
fn run_multiple_key(native_context: &mut dyn NativeContext) -> NativeResult {
    collect_each_iterator(native_context, CollectKind::CurrentKey)
}

/// Every iterator's current value or key, in a list or by info
/// (`MIT_KEYS_ASSOC`); null for an invalid iterator with `MIT_NEED_ANY`
/// (php-src's `spl_multiple_iterator_get_all`).
fn collect_each_iterator(
    native_context: &mut dyn NativeContext,
    collect_kind: CollectKind,
) -> NativeResult {
    let this_object = read_this_object(native_context)?;
    let (method_name, kind_text) = match collect_kind {
        CollectKind::CurrentValue => ("current", "current"),
        CollectKind::CurrentKey => ("key", "key"),
    };
    if with_storage(&this_object, |storage_state| storage_state.count_entries())? == 0 {
        return Err(NativeError::create_throw(
            "RuntimeException",
            format!("Called {kind_text}() on an invalid iterator"),
        ));
    }
    let iterator_flags = read_flags(&this_object)?;
    let mut result_array = PhpArray::create_empty();
    walk_storage_items::<()>(
        native_context,
        &this_object,
        |native_context, storage_entry| {
            let element_value = if is_entry_valid(native_context, &storage_entry)? {
                native_context
                    .call_method(&storage_entry.stored_object, method_name, Vec::new())?
                    .resolve_reference()
            } else if iterator_flags & NEED_ALL_FLAG != 0 {
                return Err(NativeError::create_throw(
                    "RuntimeException",
                    format!("Called {kind_text}() with non valid sub iterator"),
                ));
            } else {
                PhpValue::Null
            };
            if iterator_flags & KEYS_ASSOC_FLAG == 0 {
                let _ = result_array.push_value(element_value);
                return Ok(None);
            }
            let result_key = match &storage_entry.entry_info {
                PhpValue::Int(info_int) => ArrayKey::Int(*info_int),
                PhpValue::String(info_text) => ArrayKey::create_from_string(info_text.clone()),
                _ => {
                    return Err(NativeError::create_throw(
                        "InvalidArgumentException",
                        "Sub-Iterator is associated with NULL",
                    ));
                }
            };
            result_array.set_value(result_key, element_value);
            Ok(None)
        },
    )?;
    Ok(PhpValue::Array(result_array))
}
