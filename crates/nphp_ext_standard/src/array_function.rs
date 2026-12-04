//! Array functions.

use nphp_ext_api::nphp_runtime::allocation_counter;
use nphp_ext_api::nphp_runtime::value_comparison::check_strict_identity;
use nphp_ext_api::{
    ArithmeticOperator, ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult,
    PhpArray, PhpString, PhpValue, make_string_value,
};

use crate::sort_algorithm::{SortEntry, sort_entry_items};
use crate::string_function::compare_natural_order;

const SORT_REGULAR: i64 = 0;
const SORT_NUMERIC: i64 = 1;
const SORT_STRING: i64 = 2;
const SORT_LOCALE_STRING: i64 = 5;
const SORT_NATURAL: i64 = 6;
const SORT_FLAG_CASE: i64 = 8;

/// An array key as a PHP value.
pub fn convert_key_to_value(array_key: &ArrayKey) -> PhpValue {
    match array_key {
        ArrayKey::Int(int_key) => PhpValue::Int(*int_key),
        ArrayKey::String(string_key) => PhpValue::String(string_key.clone()),
    }
}

/// The entries of an array, values with references resolved.
fn collect_entry_items(array_value: &PhpArray) -> Vec<(ArrayKey, PhpValue)> {
    array_value
        .iterate_entry_items()
        .map(|(array_key, element_value)| (array_key, element_value.clone()))
        .collect()
}

/// A new array with the int keys renumbered from 0 and string keys kept.
fn renumber_entry_items(entry_items: Vec<(ArrayKey, PhpValue)>) -> PhpArray {
    let mut result_array = PhpArray::create_empty();
    for (array_key, element_value) in entry_items {
        match array_key {
            ArrayKey::Int(_) => {
                let _ = result_array.push_value(element_value);
            }
            string_key => result_array.set_value(string_key, element_value),
        }
    }
    result_array
}

fn build_array(entry_items: Vec<(ArrayKey, PhpValue)>) -> PhpArray {
    let mut result_array = PhpArray::create_empty();
    for (array_key, element_value) in entry_items {
        result_array.set_value(array_key, element_value);
    }
    result_array
}

/// Compares two values as the sort flags say.
fn compare_by_flags(
    native_context: &mut dyn NativeContext,
    left_value: &PhpValue,
    right_value: &PhpValue,
    sort_flags: i64,
) -> Result<i32, NativeError> {
    let left_value = left_value.resolve_reference();
    let right_value = right_value.resolve_reference();
    let ignore_case = sort_flags & SORT_FLAG_CASE != 0;
    Ok(match sort_flags & !SORT_FLAG_CASE {
        SORT_NUMERIC => {
            let left_number = native_context.convert_to_float(&left_value);
            let right_number = native_context.convert_to_float(&right_value);
            left_number
                .partial_cmp(&right_number)
                .map_or(0, |ordering| ordering as i32)
        }
        SORT_STRING | SORT_LOCALE_STRING => {
            let left_text = native_context.convert_to_string(&left_value)?;
            let right_text = native_context.convert_to_string(&right_value)?;
            if ignore_case {
                left_text
                    .get_byte_slice()
                    .to_ascii_lowercase()
                    .cmp(&right_text.get_byte_slice().to_ascii_lowercase()) as i32
            } else {
                left_text.get_byte_slice().cmp(right_text.get_byte_slice()) as i32
            }
        }
        SORT_NATURAL => {
            let left_text = native_context.convert_to_string(&left_value)?;
            let right_text = native_context.convert_to_string(&right_value)?;
            compare_natural_order(
                left_text.get_byte_slice(),
                right_text.get_byte_slice(),
                ignore_case,
            ) as i32
        }
        _ => native_context.compare_values(&left_value, &right_value),
    })
}

/// The result of a user comparison callback, as PHP reads it: an int (a
/// bool is deprecated; `false` is retried with the operands swapped).
fn call_compare_callback(
    native_context: &mut dyn NativeContext,
    callback_value: &PhpValue,
    left_value: &PhpValue,
    right_value: &PhpValue,
    has_warned_bool: &mut bool,
) -> Result<i32, NativeError> {
    let result_value = native_context.call_value(
        callback_value,
        vec![left_value.clone(), right_value.clone()],
    )?;
    if let PhpValue::Bool(bool_result) = result_value {
        if !*has_warned_bool {
            native_context.report_deprecation(
                "Returning bool from comparison function is deprecated, return an integer less than, equal to, or greater than zero",
            );
            *has_warned_bool = true;
        }
        if bool_result {
            return Ok(1);
        }
        let swapped_value = native_context.call_value(
            callback_value,
            vec![right_value.clone(), left_value.clone()],
        )?;
        return Ok(if native_context.convert_to_bool(&swapped_value) {
            -1
        } else {
            0
        });
    }
    let int_result = native_context.convert_to_int(&result_value);
    Ok(int_result.signum() as i32)
}

/// What a sort compares.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SortTarget {
    Value,
    Key,
}

/// Sorts an array by reference: `sort()`, `asort()`, `ksort()`, their
/// reverse forms and the `u*` forms with a callback.
fn sort_array_argument(
    native_context: &mut dyn NativeContext,
    sort_target: SortTarget,
    is_reverse: bool,
    keep_keys: bool,
    callback_value: Option<PhpValue>,
) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let sort_flags = if callback_value.is_none() {
        native_context.read_int_argument(1)
    } else {
        SORT_REGULAR
    };
    let mut entry_items: Vec<SortEntry<(ArrayKey, PhpValue)>> = source_array
        .iterate_entry_items()
        .enumerate()
        .map(
            |(original_position, (array_key, element_value))| SortEntry {
                sort_item: (array_key, element_value.clone()),
                original_position,
            },
        )
        .collect();
    let mut has_warned_bool = false;
    let mut compare_entry = |left_entry: &SortEntry<(ArrayKey, PhpValue)>,
                             right_entry: &SortEntry<(ArrayKey, PhpValue)>|
     -> Result<i32, NativeError> {
        let (left_item, right_item) = if is_reverse {
            (&right_entry.sort_item, &left_entry.sort_item)
        } else {
            (&left_entry.sort_item, &right_entry.sort_item)
        };
        let (left_value, right_value) = match sort_target {
            SortTarget::Value => (
                left_item.1.resolve_reference(),
                right_item.1.resolve_reference(),
            ),
            SortTarget::Key => (
                convert_key_to_value(&left_item.0),
                convert_key_to_value(&right_item.0),
            ),
        };
        let compare_result = match &callback_value {
            Some(callback_value) => call_compare_callback(
                native_context,
                callback_value,
                &left_value,
                &right_value,
                &mut has_warned_bool,
            )?,
            None => compare_by_flags(native_context, &left_value, &right_value, sort_flags)?,
        };
        if compare_result != 0 {
            return Ok(compare_result);
        }
        // Stable: equal elements keep their order.
        Ok(
            if left_entry.original_position > right_entry.original_position {
                1
            } else {
                -1
            },
        )
    };
    sort_entry_items(&mut entry_items, &mut compare_entry)?;
    let sorted_items: Vec<(ArrayKey, PhpValue)> = entry_items
        .into_iter()
        .map(|sort_entry| sort_entry.sort_item)
        .collect();
    let sorted_array = if keep_keys {
        build_array(sorted_items)
    } else {
        PhpArray::create_list(
            sorted_items
                .into_iter()
                .map(|(_, element_value)| element_value)
                .collect(),
        )
    };
    native_context.write_reference_argument(0, PhpValue::Array(sorted_array));
    Ok(PhpValue::Bool(true))
}

pub fn run_sort(native_context: &mut dyn NativeContext) -> NativeResult {
    sort_array_argument(native_context, SortTarget::Value, false, false, None)
}

pub fn run_rsort(native_context: &mut dyn NativeContext) -> NativeResult {
    sort_array_argument(native_context, SortTarget::Value, true, false, None)
}

pub fn run_asort(native_context: &mut dyn NativeContext) -> NativeResult {
    sort_array_argument(native_context, SortTarget::Value, false, true, None)
}

pub fn run_arsort(native_context: &mut dyn NativeContext) -> NativeResult {
    sort_array_argument(native_context, SortTarget::Value, true, true, None)
}

pub fn run_ksort(native_context: &mut dyn NativeContext) -> NativeResult {
    sort_array_argument(native_context, SortTarget::Key, false, true, None)
}

pub fn run_krsort(native_context: &mut dyn NativeContext) -> NativeResult {
    sort_array_argument(native_context, SortTarget::Key, true, true, None)
}

pub fn run_usort(native_context: &mut dyn NativeContext) -> NativeResult {
    let callback_value = native_context.read_argument(1);
    sort_array_argument(
        native_context,
        SortTarget::Value,
        false,
        false,
        Some(callback_value),
    )
}

pub fn run_uasort(native_context: &mut dyn NativeContext) -> NativeResult {
    let callback_value = native_context.read_argument(1);
    sort_array_argument(
        native_context,
        SortTarget::Value,
        false,
        true,
        Some(callback_value),
    )
}

pub fn run_uksort(native_context: &mut dyn NativeContext) -> NativeResult {
    let callback_value = native_context.read_argument(1);
    sort_array_argument(
        native_context,
        SortTarget::Key,
        false,
        true,
        Some(callback_value),
    )
}

/// `natsort()` and `natcasesort()`: natural order, keys kept.
fn sort_naturally(native_context: &mut dyn NativeContext, ignore_case: bool) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let mut entry_items: Vec<SortEntry<(ArrayKey, PhpValue)>> = source_array
        .iterate_entry_items()
        .enumerate()
        .map(
            |(original_position, (array_key, element_value))| SortEntry {
                sort_item: (array_key, element_value.clone()),
                original_position,
            },
        )
        .collect();
    let mut compare_entry = |left_entry: &SortEntry<(ArrayKey, PhpValue)>,
                             right_entry: &SortEntry<(ArrayKey, PhpValue)>|
     -> Result<i32, NativeError> {
        let left_text = native_context.convert_to_string(&left_entry.sort_item.1)?;
        let right_text = native_context.convert_to_string(&right_entry.sort_item.1)?;
        let compare_result = compare_natural_order(
            left_text.get_byte_slice(),
            right_text.get_byte_slice(),
            ignore_case,
        ) as i32;
        if compare_result != 0 {
            return Ok(compare_result);
        }
        Ok(
            if left_entry.original_position > right_entry.original_position {
                1
            } else {
                -1
            },
        )
    };
    sort_entry_items(&mut entry_items, &mut compare_entry)?;
    let sorted_array = build_array(
        entry_items
            .into_iter()
            .map(|sort_entry| sort_entry.sort_item)
            .collect(),
    );
    native_context.write_reference_argument(0, PhpValue::Array(sorted_array));
    Ok(PhpValue::Bool(true))
}

pub fn run_natsort(native_context: &mut dyn NativeContext) -> NativeResult {
    sort_naturally(native_context, false)
}

pub fn run_natcasesort(native_context: &mut dyn NativeContext) -> NativeResult {
    sort_naturally(native_context, true)
}

/// `in_array(mixed $needle, array $haystack, bool $strict = false): bool`
pub fn run_in_array(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(search_value(native_context)?.is_some()))
}

/// `array_search(mixed $needle, array $haystack, bool $strict = false): int|string|false`
pub fn run_array_search(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(match search_value(native_context)? {
        Some(array_key) => convert_key_to_value(&array_key),
        None => PhpValue::Bool(false),
    })
}

fn search_value(native_context: &mut dyn NativeContext) -> Result<Option<ArrayKey>, NativeError> {
    let needle_value = native_context.read_argument(0);
    let haystack_array = native_context.read_array_argument(1);
    let is_strict = native_context.read_bool_argument(2);
    for (array_key, element_value) in haystack_array.iterate_entry_items() {
        let element_value = element_value.resolve_reference();
        let is_match = if is_strict {
            check_strict_identity(&element_value, &needle_value)
        } else {
            native_context.check_loose_equality(&element_value, &needle_value)
        };
        if is_match {
            return Ok(Some(array_key));
        }
    }
    Ok(None)
}

/// `array_merge(array ...$arrays): array`
pub fn run_array_merge(native_context: &mut dyn NativeContext) -> NativeResult {
    let array_items = read_array_variadic(native_context, 0)?;
    let mut result_array = PhpArray::create_empty();
    for source_array in &array_items {
        for (array_key, element_value) in source_array.iterate_entry_items() {
            match array_key {
                ArrayKey::Int(_) => {
                    let _ = result_array.push_value(element_value.clone());
                }
                string_key => result_array.set_value(string_key, element_value.clone()),
            }
        }
    }
    Ok(PhpValue::Array(result_array))
}

/// The arrays of a variadic `array ...$arrays` parameter, with PHP's
/// error for a non-array.
fn read_array_variadic(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<Vec<PhpArray>, NativeError> {
    let mut array_items = Vec::new();
    if let PhpValue::Array(variadic_array) = native_context.read_argument(parameter_index) {
        for (argument_index, (_, argument_value)) in
            variadic_array.iterate_entry_items().enumerate()
        {
            match argument_value.resolve_reference() {
                PhpValue::Array(source_array) => array_items.push(source_array),
                other_value => {
                    return Err(NativeError::create_type_error(format!(
                        "{}(): Argument #{} must be of type array, {} given",
                        native_context.get_function_name(),
                        parameter_index + argument_index + 1,
                        other_value.get_type_name()
                    )));
                }
            }
        }
    }
    Ok(array_items)
}

/// `array_merge_recursive(array ...$arrays): array`
pub fn run_array_merge_recursive(native_context: &mut dyn NativeContext) -> NativeResult {
    let array_items = read_array_variadic(native_context, 0)?;
    let mut result_array = PhpArray::create_empty();
    for source_array in &array_items {
        merge_recursively(&mut result_array, source_array);
    }
    Ok(PhpValue::Array(result_array))
}

fn merge_recursively(target_array: &mut PhpArray, source_array: &PhpArray) {
    for (array_key, element_value) in source_array.iterate_entry_items() {
        let element_value = element_value.resolve_reference();
        match array_key {
            ArrayKey::Int(_) => {
                let _ = target_array.push_value(element_value);
            }
            string_key => {
                let merged_value = match target_array
                    .get_value(&string_key)
                    .map(PhpValue::resolve_reference)
                {
                    Some(existing_value) => {
                        let mut merged_array = match existing_value {
                            PhpValue::Array(existing_array) => existing_array,
                            other_value => PhpArray::create_list(vec![other_value]),
                        };
                        match &element_value {
                            PhpValue::Array(element_array) => {
                                merge_recursively(&mut merged_array, element_array)
                            }
                            other_value => {
                                let _ = merged_array.push_value(other_value.clone());
                            }
                        }
                        PhpValue::Array(merged_array)
                    }
                    None => element_value,
                };
                target_array.set_value(string_key, merged_value);
            }
        }
    }
}

/// `array_replace(array $array, array ...$replacements): array`
pub fn run_array_replace(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut result_array = native_context.read_array_argument(0);
    for replace_array in read_array_variadic(native_context, 1)? {
        for (array_key, element_value) in replace_array.iterate_entry_items() {
            result_array.set_value(array_key, element_value.clone());
        }
    }
    Ok(PhpValue::Array(result_array))
}

/// `array_replace_recursive(array $array, array ...$replacements): array`
pub fn run_array_replace_recursive(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut result_array = native_context.read_array_argument(0);
    for replace_array in read_array_variadic(native_context, 1)? {
        replace_recursively(&mut result_array, &replace_array);
    }
    Ok(PhpValue::Array(result_array))
}

fn replace_recursively(target_array: &mut PhpArray, replace_array: &PhpArray) {
    for (array_key, element_value) in replace_array.iterate_entry_items() {
        let element_value = element_value.resolve_reference();
        let replaced_value = match (
            target_array
                .get_value(&array_key)
                .map(PhpValue::resolve_reference),
            &element_value,
        ) {
            (Some(PhpValue::Array(mut existing_array)), PhpValue::Array(element_array)) => {
                replace_recursively(&mut existing_array, element_array);
                PhpValue::Array(existing_array)
            }
            _ => element_value,
        };
        target_array.set_value(array_key, replaced_value);
    }
}

/// `array_keys(array $array, mixed $filter_value = UNKNOWN, bool $strict = false): array`
pub fn run_array_keys(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let filter_value = native_context
        .is_argument_passed(1)
        .then(|| native_context.read_argument(1));
    let is_strict = native_context.read_bool_argument(2);
    let mut key_items = Vec::new();
    for (array_key, element_value) in source_array.iterate_entry_items() {
        if let Some(filter_value) = &filter_value {
            let element_value = element_value.resolve_reference();
            let is_match = if is_strict {
                check_strict_identity(&element_value, filter_value)
            } else {
                native_context.check_loose_equality(&element_value, filter_value)
            };
            if !is_match {
                continue;
            }
        }
        key_items.push(convert_key_to_value(&array_key));
    }
    Ok(PhpValue::Array(PhpArray::create_list(key_items)))
}

pub fn run_array_values(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    if source_array.is_packed_list() {
        return Ok(PhpValue::Array(source_array));
    }
    Ok(PhpValue::Array(PhpArray::create_list(
        source_array
            .iterate_entry_items()
            .map(|(_, element_value)| element_value.clone())
            .collect(),
    )))
}

pub fn run_array_key_exists(native_context: &mut dyn NativeContext) -> NativeResult {
    let key_value = native_context.read_argument(0);
    let source_array = native_context.read_array_argument(1);
    let array_key = match key_value {
        PhpValue::Int(int_key) => ArrayKey::Int(int_key),
        PhpValue::String(string_key) => ArrayKey::create_from_string(string_key),
        PhpValue::Null => {
            native_context.report_diagnostic(
                nphp_ext_api::DiagnosticLevel::Deprecated,
                "Using null as the key parameter for array_key_exists() is deprecated, use an empty string instead".to_string(),
            );
            ArrayKey::String(PhpString::create_empty())
        }
        PhpValue::Bool(bool_key) => ArrayKey::Int(i64::from(bool_key)),
        PhpValue::Float(_) => native_context.convert_to_array_key(&key_value)?,
        _ => {
            return Err(native_context.create_argument_error(
                "TypeError",
                1,
                "key",
                "must be a valid array offset type",
            ));
        }
    };
    Ok(PhpValue::Bool(source_array.contains_key(&array_key)))
}

/// `array_map(?callable $callback, array $array, array ...$arrays): array`
pub fn run_array_map(native_context: &mut dyn NativeContext) -> NativeResult {
    let callback_value = native_context.read_argument(0);
    let first_array = native_context.read_array_argument(1);
    let extra_items = read_array_variadic(native_context, 2)?;
    if extra_items.is_empty() {
        if matches!(callback_value, PhpValue::Null) {
            return Ok(PhpValue::Array(first_array));
        }
        let mut result_array = PhpArray::create_empty();
        for (array_key, element_value) in first_array.iterate_entry_items() {
            let mapped_value = native_context
                .call_value(&callback_value, vec![element_value.resolve_reference()])?;
            result_array.set_value(array_key, mapped_value);
        }
        return Ok(PhpValue::Array(result_array));
    }
    let all_items: Vec<Vec<PhpValue>> = std::iter::once(&first_array)
        .chain(extra_items.iter())
        .map(|source_array| {
            source_array
                .iterate_entry_items()
                .map(|(_, element_value)| element_value.resolve_reference())
                .collect()
        })
        .collect();
    let longest_length = all_items.iter().map(Vec::len).max().unwrap_or(0);
    let mut result_items = Vec::with_capacity(longest_length);
    for element_index in 0..longest_length {
        let argument_items: Vec<PhpValue> = all_items
            .iter()
            .map(|value_items| {
                value_items
                    .get(element_index)
                    .cloned()
                    .unwrap_or(PhpValue::Null)
            })
            .collect();
        if matches!(callback_value, PhpValue::Null) {
            result_items.push(PhpValue::Array(PhpArray::create_list(argument_items)));
        } else {
            result_items.push(native_context.call_value(&callback_value, argument_items)?);
        }
    }
    Ok(PhpValue::Array(PhpArray::create_list(result_items)))
}

/// `array_filter(array $array, ?callable $callback = null, int $mode = 0): array`
pub fn run_array_filter(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let callback_value = native_context.read_argument(1);
    let filter_mode = native_context.read_int_argument(2);
    let mut result_array = PhpArray::create_empty();
    for (array_key, element_value) in source_array.iterate_entry_items() {
        let element_value = element_value.resolve_reference();
        let keep_value = if matches!(callback_value, PhpValue::Null) {
            native_context.convert_to_bool(&element_value)
        } else {
            let argument_items = match filter_mode {
                // ARRAY_FILTER_USE_KEY
                2 => vec![convert_key_to_value(&array_key)],
                // ARRAY_FILTER_USE_BOTH
                1 => vec![element_value.clone(), convert_key_to_value(&array_key)],
                _ => vec![element_value.clone()],
            };
            let result_value = native_context.call_value(&callback_value, argument_items)?;
            native_context.convert_to_bool(&result_value)
        };
        if keep_value {
            result_array.set_value(array_key, element_value);
        }
    }
    Ok(PhpValue::Array(result_array))
}

/// `array_reduce(array $array, callable $callback, mixed $initial = null): mixed`
pub fn run_array_reduce(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let callback_value = native_context.read_argument(1);
    let mut carry_value = native_context.read_argument(2);
    for (_, element_value) in source_array.iterate_entry_items() {
        carry_value = native_context.call_value(
            &callback_value,
            vec![carry_value, element_value.resolve_reference()],
        )?;
    }
    Ok(carry_value)
}

/// `array_walk(array|object &$array, callable $callback, mixed $arg = UNKNOWN): true`
fn walk_array(native_context: &mut dyn NativeContext, is_recursive: bool) -> NativeResult {
    let callback_value = native_context.read_argument(1);
    let extra_argument = native_context
        .is_argument_passed(2)
        .then(|| native_context.read_argument(2));
    match native_context.read_argument(0) {
        PhpValue::Array(_) => {}
        PhpValue::Object(object_handle) => {
            walk_object_properties(
                native_context,
                &object_handle,
                &callback_value,
                extra_argument.as_ref(),
            )?;
            return Ok(PhpValue::Bool(true));
        }
        _ => return Ok(PhpValue::Bool(true)),
    }
    // php-src's `php_array_walk()` walks the array itself, by position:
    // elements the callback adds are visited, removed ones are skipped.
    update_walked_array(native_context, &mut PhpArray::begin_iteration);
    let walk_result = walk_live_array(
        native_context,
        &callback_value,
        extra_argument.as_ref(),
        is_recursive,
    );
    update_walked_array(native_context, &mut PhpArray::end_iteration);
    walk_result?;
    Ok(PhpValue::Bool(true))
}

/// `array_walk()` on an object: its properties, each changed in place.
fn walk_object_properties(
    native_context: &mut dyn NativeContext,
    object_handle: &nphp_ext_api::ObjectHandle,
    callback_value: &PhpValue,
    extra_argument: Option<&PhpValue>,
) -> Result<(), NativeError> {
    let property_key_items: Vec<ArrayKey> = object_handle
        .get_property_table()
        .iterate_entry_items()
        .map(|(property_key, _)| property_key)
        .collect();
    for property_key in property_key_items {
        let Some(property_value) = object_handle
            .get_property_table()
            .get_value(&property_key)
            .cloned()
        else {
            continue;
        };
        let element_cell = match property_value {
            PhpValue::Reference(element_cell) => element_cell,
            PhpValue::Uninitialized => continue,
            plain_value => nphp_ext_api::PhpReference::create_reference(plain_value),
        };
        let mut argument_items = vec![
            PhpValue::Reference(element_cell.clone()),
            convert_key_to_value(&property_key),
        ];
        if let Some(extra_argument) = extra_argument {
            argument_items.push(extra_argument.clone());
        }
        let call_result = native_context.call_value(callback_value, argument_items);
        let new_value = element_cell.get_value();
        object_handle.update_property_table(|property_table| {
            if let Some(slot_value) = property_table.get_value_mut(&property_key) {
                match slot_value {
                    PhpValue::Reference(slot_cell)
                        if slot_cell.is_same_reference(&element_cell) => {}
                    PhpValue::Reference(slot_cell) => slot_cell.set_value(new_value),
                    _ => *slot_value = new_value,
                }
            }
        });
        call_result?;
    }
    Ok(())
}

/// Runs `array_update` on the walked array (the first argument), when it
/// is still an array.
fn update_walked_array(
    native_context: &mut dyn NativeContext,
    array_update: &mut dyn FnMut(&mut PhpArray),
) {
    native_context.update_reference_argument(0, &mut |slot_value| {
        if let PhpValue::Array(walked_array) = slot_value {
            array_update(walked_array);
        }
    });
}

/// One step of the walk: the element at or after `walk_position`, made a
/// reference in place so the callback can change it.
enum WalkStep {
    Element {
        slot_position: usize,
        array_key: ArrayKey,
        element_cell: nphp_ext_api::PhpReference,
        /// Whether the walk made the reference (and undoes it after).
        is_new_reference: bool,
    },
    Nested {
        slot_position: usize,
        array_key: ArrayKey,
        inner_array: PhpArray,
    },
    Finished,
}

fn walk_live_array(
    native_context: &mut dyn NativeContext,
    callback_value: &PhpValue,
    extra_argument: Option<&PhpValue>,
    is_recursive: bool,
) -> Result<(), NativeError> {
    let mut walk_position = 0;
    let mut walked_storage_id = None;
    loop {
        let mut walk_step = WalkStep::Finished;
        update_walked_array(native_context, &mut |walked_array| {
            // The callback gave the variable another array: the walk goes
            // on over that one, from its start (php-src's
            // `zend_hash_iterator_pos()`). A copy made on a change is the
            // same array.
            if let Some(storage_id) = walked_storage_id
                && walked_array.get_storage_id() != storage_id
                && !walked_array.is_copy_of(storage_id)
            {
                walked_array.begin_iteration();
                walk_position = 0;
            }
            let Some(slot_position) = walked_array.find_next_position(walk_position) else {
                return;
            };
            let Some(array_key) = walked_array
                .get_entry_at_position(slot_position)
                .map(|(array_key, _)| array_key)
            else {
                return;
            };
            let Some(slot_value) = walked_array.get_value_mut_at_position(slot_position) else {
                return;
            };
            if is_recursive && let PhpValue::Array(inner_array) = slot_value.resolve_reference() {
                walk_step = WalkStep::Nested {
                    slot_position,
                    array_key,
                    inner_array,
                };
                walked_storage_id = Some(walked_array.get_storage_id());
                return;
            }
            walk_step = match slot_value {
                PhpValue::Reference(element_cell) => WalkStep::Element {
                    slot_position,
                    array_key,
                    element_cell: element_cell.clone(),
                    is_new_reference: false,
                },
                _ => {
                    let element_cell =
                        nphp_ext_api::PhpReference::create_reference(std::mem::take(slot_value));
                    *slot_value = PhpValue::Reference(element_cell.clone());
                    WalkStep::Element {
                        slot_position,
                        array_key,
                        element_cell,
                        is_new_reference: true,
                    }
                }
            };
            walked_storage_id = Some(walked_array.get_storage_id());
        });
        match walk_step {
            WalkStep::Finished => return Ok(()),
            WalkStep::Nested {
                slot_position,
                array_key,
                inner_array,
            } => {
                walk_position = slot_position + 1;
                let walked_inner = walk_entries(
                    native_context,
                    inner_array,
                    callback_value,
                    extra_argument,
                    true,
                )?;
                let mut walked_inner = Some(walked_inner);
                update_walked_array(native_context, &mut |walked_array| {
                    if let Some(slot_value) = walked_array.get_value_mut(&array_key)
                        && let Some(walked_inner) = walked_inner.take()
                    {
                        match slot_value {
                            PhpValue::Reference(element_cell) => {
                                element_cell.set_value(PhpValue::Array(walked_inner))
                            }
                            _ => *slot_value = PhpValue::Array(walked_inner),
                        }
                    }
                });
            }
            WalkStep::Element {
                slot_position,
                array_key,
                element_cell,
                is_new_reference,
            } => {
                walk_position = slot_position + 1;
                let mut argument_items = vec![
                    PhpValue::Reference(element_cell.clone()),
                    convert_key_to_value(&array_key),
                ];
                if let Some(extra_argument) = extra_argument {
                    argument_items.push(extra_argument.clone());
                }
                let call_result = native_context.call_value(callback_value, argument_items);
                // The element stops being a reference when only the walk
                // made it one.
                // (A thrown exception's trace may still hold it.)
                if is_new_reference {
                    let is_thrown = call_result.is_err();
                    update_walked_array(native_context, &mut |walked_array| {
                        if let Some(slot_value) = walked_array.get_value_mut(&array_key)
                            && let PhpValue::Reference(slot_cell) = slot_value
                            && slot_cell.is_same_reference(&element_cell)
                            && (is_thrown || slot_cell.get_binding_count() <= 2)
                        {
                            *slot_value = slot_cell.get_value();
                        }
                    });
                }
                call_result?;
            }
        }
    }
}

/// Calls the callback with each element by reference; the changes it
/// makes are kept.
fn walk_entries(
    native_context: &mut dyn NativeContext,
    walked_array: PhpArray,
    callback_value: &PhpValue,
    extra_argument: Option<&PhpValue>,
    is_recursive: bool,
) -> Result<PhpArray, NativeError> {
    let mut result_array = walked_array.clone();
    for (array_key, element_value) in walked_array.iterate_entry_items() {
        let element_value = element_value.resolve_reference();
        if is_recursive && let PhpValue::Array(inner_array) = &element_value {
            let walked_inner = walk_entries(
                native_context,
                inner_array.clone(),
                callback_value,
                extra_argument,
                true,
            )?;
            result_array.set_value(array_key, PhpValue::Array(walked_inner));
            continue;
        }
        let element_cell = nphp_ext_api::PhpReference::create_reference(element_value);
        let mut argument_items = vec![
            PhpValue::Reference(element_cell.clone()),
            convert_key_to_value(&array_key),
        ];
        if let Some(extra_argument) = extra_argument {
            argument_items.push(extra_argument.clone());
        }
        native_context.call_value(callback_value, argument_items)?;
        result_array.set_value(array_key, element_cell.get_value());
    }
    Ok(result_array)
}

pub fn run_array_walk(native_context: &mut dyn NativeContext) -> NativeResult {
    walk_array(native_context, false)
}

pub fn run_array_walk_recursive(native_context: &mut dyn NativeContext) -> NativeResult {
    walk_array(native_context, true)
}

/// `array_unique(array $array, int $flags = SORT_STRING): array`
pub fn run_array_unique(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let sort_flags = native_context.read_int_argument(1);
    let mut kept_items: Vec<(ArrayKey, PhpValue)> = Vec::new();
    if sort_flags == SORT_STRING {
        let mut seen_set = std::collections::HashSet::new();
        for (array_key, element_value) in source_array.iterate_entry_items() {
            let element_text =
                native_context.convert_to_string(&element_value.resolve_reference())?;
            if seen_set.insert(element_text.get_byte_slice().to_vec()) {
                kept_items.push((array_key, element_value.clone()));
            }
        }
    } else {
        for (array_key, element_value) in source_array.iterate_entry_items() {
            let element_value = element_value.resolve_reference();
            let mut is_duplicate = false;
            for (_, kept_value) in &kept_items {
                if compare_by_flags(
                    native_context,
                    &kept_value.resolve_reference(),
                    &element_value,
                    sort_flags,
                )? == 0
                {
                    is_duplicate = true;
                    break;
                }
            }
            if !is_duplicate {
                kept_items.push((array_key, element_value));
            }
        }
    }
    Ok(PhpValue::Array(build_array(kept_items)))
}

/// `array_pop(array &$array): mixed`
pub fn run_array_pop(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut popped_value = PhpValue::Null;
    native_context.update_reference_argument(0, &mut |slot_value| {
        let PhpValue::Array(source_array) = slot_value else {
            return;
        };
        let Some((last_key, _)) = source_array.find_last_entry() else {
            return;
        };
        if let Some(removed_value) = source_array.remove_value(&last_key) {
            popped_value = removed_value.resolve_reference();
        }
        if let ArrayKey::Int(int_key) = last_key
            && int_key + 1 == source_array.get_next_free_index()
            && int_key >= 0
        {
            source_array.set_next_free_index(int_key);
        }
        source_array.reset_pointer();
    });
    Ok(popped_value)
}

/// `array_shift(array &$array): mixed`
pub fn run_array_shift(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let mut entry_items = collect_entry_items(&source_array);
    if entry_items.is_empty() {
        return Ok(PhpValue::Null);
    }
    let (_, shifted_value) = entry_items.remove(0);
    native_context.write_reference_argument(0, PhpValue::Array(renumber_entry_items(entry_items)));
    Ok(shifted_value.resolve_reference())
}

/// `array_unshift(array &$array, mixed ...$values): int`
pub fn run_array_unshift(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let PhpValue::Array(new_value_array) = native_context.read_argument(1) else {
        return Ok(PhpValue::Int(source_array.get_length() as i64));
    };
    let mut entry_items: Vec<(ArrayKey, PhpValue)> = new_value_array
        .iterate_entry_items()
        .map(|(_, element_value)| (ArrayKey::Int(0), element_value.clone()))
        .collect();
    entry_items.extend(collect_entry_items(&source_array));
    let result_array = renumber_entry_items(entry_items);
    let result_length = result_array.get_length();
    native_context.write_reference_argument(0, PhpValue::Array(result_array));
    Ok(PhpValue::Int(result_length as i64))
}

/// `array_push(array &$array, mixed ...$values): int`
pub fn run_array_push(native_context: &mut dyn NativeContext) -> NativeResult {
    let PhpValue::Array(new_value_array) = native_context.read_argument(1) else {
        return Ok(PhpValue::Int(0));
    };
    let mut push_failed = false;
    let mut result_length = 0;
    native_context.update_reference_argument(0, &mut |slot_value| {
        let PhpValue::Array(target_array) = slot_value else {
            return;
        };
        for (_, element_value) in new_value_array.iterate_entry_items() {
            if target_array.push_value(element_value.clone()).is_err() {
                push_failed = true;
                return;
            }
        }
        result_length = target_array.get_length();
    });
    if push_failed {
        return Err(NativeError::create_throw(
            "Error",
            "Cannot add element to the array as the next element is already occupied",
        ));
    }
    Ok(PhpValue::Int(result_length as i64))
}

/// `array_slice(array $array, int $offset, ?int $length = null, bool $preserve_keys = false): array`
pub fn run_array_slice(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let start_offset = native_context.read_int_argument(1);
    let slice_length = native_context.read_optional_int_argument(2);
    let preserve_keys = native_context.read_bool_argument(3);
    let (slice_start, slice_end) = crate::string_function::find_substring_range(
        source_array.get_length(),
        start_offset,
        slice_length,
    );
    let entry_items: Vec<(ArrayKey, PhpValue)> = source_array
        .iterate_entry_items()
        .skip(slice_start)
        .take(slice_end - slice_start)
        .map(|(array_key, element_value)| (array_key, element_value.clone()))
        .collect();
    Ok(PhpValue::Array(if preserve_keys {
        build_array(entry_items)
    } else {
        renumber_entry_items(entry_items)
    }))
}

/// `array_splice(array &$array, int $offset, ?int $length = null, mixed $replacement = []): array`
pub fn run_array_splice(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let start_offset = native_context.read_int_argument(1);
    let slice_length = native_context.read_optional_int_argument(2);
    let replacement_items: Vec<PhpValue> = match native_context.read_argument(3) {
        PhpValue::Array(replacement_array) => replacement_array
            .iterate_entry_items()
            .map(|(_, element_value)| element_value.clone())
            .collect(),
        PhpValue::Null if !native_context.is_argument_passed(3) => Vec::new(),
        other_value => vec![other_value],
    };
    let (slice_start, slice_end) = crate::string_function::find_substring_range(
        source_array.get_length(),
        start_offset,
        slice_length,
    );
    let mut kept_items = Vec::new();
    let mut removed_items = Vec::new();
    for (entry_position, (array_key, element_value)) in
        source_array.iterate_entry_items().enumerate()
    {
        if entry_position == slice_start {
            kept_items.extend(
                replacement_items
                    .iter()
                    .map(|replacement_value| (ArrayKey::Int(0), replacement_value.clone())),
            );
        }
        if entry_position >= slice_start && entry_position < slice_end {
            removed_items.push((array_key, element_value.clone()));
        } else {
            kept_items.push((array_key, element_value.clone()));
        }
    }
    if slice_start >= source_array.get_length() {
        kept_items.extend(
            replacement_items
                .into_iter()
                .map(|replacement_value| (ArrayKey::Int(0), replacement_value)),
        );
    }
    native_context.write_reference_argument(0, PhpValue::Array(renumber_entry_items(kept_items)));
    Ok(PhpValue::Array(renumber_entry_items(removed_items)))
}

/// `array_reverse(array $array, bool $preserve_keys = false): array`
pub fn run_array_reverse(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let preserve_keys = native_context.read_bool_argument(1);
    let mut entry_items = collect_entry_items(&source_array);
    entry_items.reverse();
    Ok(PhpValue::Array(if preserve_keys {
        build_array(entry_items)
    } else {
        renumber_entry_items(entry_items)
    }))
}

/// `array_flip(array $array): array`
pub fn run_array_flip(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let mut result_array = PhpArray::create_empty();
    for (array_key, element_value) in source_array.iterate_entry_items() {
        match element_value.resolve_reference() {
            PhpValue::Int(int_value) => {
                result_array.set_value(ArrayKey::Int(int_value), convert_key_to_value(&array_key))
            }
            PhpValue::String(string_value) => result_array.set_value(
                ArrayKey::create_from_string(string_value),
                convert_key_to_value(&array_key),
            ),
            _ => native_context
                .report_warning("Can only flip string and integer values, entry skipped"),
        }
    }
    Ok(PhpValue::Array(result_array))
}

/// `array_fill(int $start_index, int $count, mixed $value): array`
pub fn run_array_fill(native_context: &mut dyn NativeContext) -> NativeResult {
    let start_index = native_context.read_int_argument(0);
    let fill_count = native_context.read_int_argument(1);
    let fill_value = native_context.read_argument(2);
    if fill_count < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "count",
            "must be greater than or equal to 0",
        ));
    }
    if fill_count >= 1 << 27 {
        return Err(native_context.create_argument_error("ValueError", 2, "count", "is too large"));
    }
    let mut result_array = PhpArray::create_empty();
    for fill_offset in 0..fill_count {
        if fill_offset == 0 {
            result_array.set_value(ArrayKey::Int(start_index), fill_value.clone());
        } else if result_array.push_value(fill_value.clone()).is_err() {
            return Err(NativeError::create_throw(
                "Error",
                "Cannot add element to the array as the next element is already occupied",
            ));
        }
    }
    Ok(PhpValue::Array(result_array))
}

/// `array_fill_keys(array $keys, mixed $value): array`
pub fn run_array_fill_keys(native_context: &mut dyn NativeContext) -> NativeResult {
    let key_array = native_context.read_array_argument(0);
    let fill_value = native_context.read_argument(1);
    let mut result_array = PhpArray::create_empty();
    for (_, key_value) in key_array.iterate_entry_items() {
        let array_key = match key_value.resolve_reference() {
            PhpValue::Int(int_key) => ArrayKey::Int(int_key),
            other_value => {
                ArrayKey::create_from_string(native_context.convert_to_string(&other_value)?)
            }
        };
        result_array.set_value(array_key, fill_value.clone());
    }
    Ok(PhpValue::Array(result_array))
}

/// `array_combine(array $keys, array $values): array`
pub fn run_array_combine(native_context: &mut dyn NativeContext) -> NativeResult {
    let key_array = native_context.read_array_argument(0);
    let value_array = native_context.read_array_argument(1);
    if key_array.get_length() != value_array.get_length() {
        return Err(NativeError::create_value_error(
            "array_combine(): Argument #1 ($keys) and argument #2 ($values) must have the same number of elements",
        ));
    }
    let mut result_array = PhpArray::create_empty();
    for ((_, key_value), (_, element_value)) in key_array
        .iterate_entry_items()
        .zip(value_array.iterate_entry_items())
    {
        let array_key = match key_value.resolve_reference() {
            PhpValue::Int(int_key) => ArrayKey::Int(int_key),
            other_value => {
                ArrayKey::create_from_string(native_context.convert_to_string(&other_value)?)
            }
        };
        result_array.set_value(array_key, element_value.clone());
    }
    Ok(PhpValue::Array(result_array))
}

/// `array_is_list(array $array): bool`
pub fn run_array_is_list(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    Ok(PhpValue::Bool(
        source_array
            .iterate_entry_items()
            .enumerate()
            .all(|(expected_index, (array_key, _))| {
                array_key == ArrayKey::Int(expected_index as i64)
            }),
    ))
}

pub fn run_array_key_first(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    Ok(source_array
        .iterate_entry_items()
        .next()
        .map_or(PhpValue::Null, |(array_key, _)| {
            convert_key_to_value(&array_key)
        }))
}

pub fn run_array_key_last(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    Ok(source_array
        .iterate_entry_items()
        .last()
        .map_or(PhpValue::Null, |(array_key, _)| {
            convert_key_to_value(&array_key)
        }))
}

pub fn run_array_first(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    Ok(source_array
        .iterate_entry_items()
        .next()
        .map_or(PhpValue::Null, |(_, element_value)| {
            element_value.resolve_reference()
        }))
}

pub fn run_array_last(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    Ok(source_array
        .iterate_entry_items()
        .last()
        .map_or(PhpValue::Null, |(_, element_value)| {
            element_value.resolve_reference()
        }))
}

/// `array_find()`, `array_find_key()`, `array_any()` and `array_all()`:
/// the first element the callback accepts.
fn find_matching_entry(
    native_context: &mut dyn NativeContext,
) -> Result<Option<(ArrayKey, PhpValue)>, NativeError> {
    let source_array = native_context.read_array_argument(0);
    let callback_value = native_context.read_argument(1);
    for (array_key, element_value) in source_array.iterate_entry_items() {
        let element_value = element_value.resolve_reference();
        let result_value = native_context.call_value(
            &callback_value,
            vec![element_value.clone(), convert_key_to_value(&array_key)],
        )?;
        if native_context.convert_to_bool(&result_value) {
            return Ok(Some((array_key, element_value)));
        }
    }
    Ok(None)
}

pub fn run_array_find(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(find_matching_entry(native_context)?
        .map_or(PhpValue::Null, |(_, element_value)| element_value))
}

pub fn run_array_find_key(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(
        find_matching_entry(native_context)?.map_or(PhpValue::Null, |(array_key, _)| {
            convert_key_to_value(&array_key)
        }),
    )
}

pub fn run_array_any(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(
        find_matching_entry(native_context)?.is_some(),
    ))
}

pub fn run_array_all(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let callback_value = native_context.read_argument(1);
    for (array_key, element_value) in source_array.iterate_entry_items() {
        let result_value = native_context.call_value(
            &callback_value,
            vec![
                element_value.resolve_reference(),
                convert_key_to_value(&array_key),
            ],
        )?;
        if !native_context.convert_to_bool(&result_value) {
            return Ok(PhpValue::Bool(false));
        }
    }
    Ok(PhpValue::Bool(true))
}

/// How set operations (`array_diff()`, `array_intersect()` and friends)
/// compare.
#[derive(Clone, Copy)]
enum SetCompare {
    /// Values as strings.
    ValueString,
    /// Keys only.
    KeyOnly,
    /// Keys, and values as strings.
    KeyAndValue,
}

/// `array_diff()` and friends, `array_intersect()` and friends. The
/// `value_callback` and `key_callback` replace the string and key
/// comparisons of the `u*` variants.
fn compute_set_operation(
    native_context: &mut dyn NativeContext,
    set_compare: SetCompare,
    is_intersection: bool,
    value_callback: Option<PhpValue>,
    key_callback: Option<PhpValue>,
) -> NativeResult {
    let first_array = native_context.read_array_argument(0);
    let other_items = read_array_variadic(native_context, 1)?;
    let mut has_warned_bool = false;
    let mut result_array = PhpArray::create_empty();
    for (array_key, element_value) in first_array.iterate_entry_items() {
        let element_value = element_value.resolve_reference();
        let element_text = match set_compare {
            SetCompare::KeyOnly => None,
            _ if value_callback.is_some() => None,
            _ => Some(native_context.convert_to_string(&element_value)?),
        };
        let mut found_in_all = true;
        let mut found_in_any = false;
        for other_array in &other_items {
            let mut is_found = false;
            for (other_key, other_value) in other_array.iterate_entry_items() {
                let key_matches = match set_compare {
                    SetCompare::ValueString => true,
                    _ => match &key_callback {
                        Some(key_callback) => {
                            call_compare_callback(
                                native_context,
                                key_callback,
                                &convert_key_to_value(&array_key),
                                &convert_key_to_value(&other_key),
                                &mut has_warned_bool,
                            )? == 0
                        }
                        None => array_key == other_key,
                    },
                };
                if !key_matches {
                    continue;
                }
                let value_matches = match set_compare {
                    SetCompare::KeyOnly => true,
                    _ => match &value_callback {
                        Some(value_callback) => {
                            call_compare_callback(
                                native_context,
                                value_callback,
                                &element_value,
                                &other_value.resolve_reference(),
                                &mut has_warned_bool,
                            )? == 0
                        }
                        None => {
                            let other_text = native_context
                                .convert_to_string(&other_value.resolve_reference())?;
                            element_text.as_ref().is_some_and(|element_text| {
                                element_text.get_byte_slice() == other_text.get_byte_slice()
                            })
                        }
                    },
                };
                if value_matches {
                    is_found = true;
                    break;
                }
            }
            found_in_all &= is_found;
            found_in_any |= is_found;
        }
        let keep_entry = if is_intersection {
            found_in_all
        } else {
            !found_in_any
        };
        if keep_entry {
            result_array.set_value(array_key, element_value);
        }
    }
    Ok(PhpValue::Array(result_array))
}

/// Splits a `u*` set function's variadic arguments: the arrays, then
/// `callback_count` callbacks.
fn split_callback_arguments(
    native_context: &mut dyn NativeContext,
    callback_count: usize,
) -> Result<(Vec<PhpArray>, Vec<PhpValue>), NativeError> {
    let PhpValue::Array(variadic_array) = native_context.read_argument(1) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let mut argument_items: Vec<PhpValue> = variadic_array
        .iterate_entry_items()
        .map(|(_, element_value)| element_value.resolve_reference())
        .collect();
    if argument_items.len() < callback_count {
        return Err(NativeError::create_throw(
            "ArgumentCountError",
            format!(
                "At least {} arguments are required, {} given",
                callback_count + 1,
                argument_items.len() + 1
            ),
        ));
    }
    let callback_items = argument_items.split_off(argument_items.len() - callback_count);
    for (callback_index, callback_value) in callback_items.iter().enumerate() {
        if !native_context.check_callable(callback_value) {
            return Err(NativeError::create_type_error(format!(
                "{}(): Argument #{} must be a valid callback, {}",
                native_context.get_function_name(),
                argument_items.len() + 2 + callback_index,
                describe_callable_problem(callback_value)
            )));
        }
    }
    let mut array_items = Vec::new();
    for (argument_index, argument_value) in argument_items.into_iter().enumerate() {
        match argument_value {
            PhpValue::Array(source_array) => array_items.push(source_array),
            other_value => {
                return Err(NativeError::create_type_error(format!(
                    "{}(): Argument #{} must be of type array, {} given",
                    native_context.get_function_name(),
                    argument_index + 2,
                    other_value.get_type_name()
                )));
            }
        }
    }
    Ok((array_items, callback_items))
}

fn describe_callable_problem(callback_value: &PhpValue) -> String {
    match callback_value {
        PhpValue::String(function_name) => format!(
            "function \"{}\" not found or invalid function name",
            function_name.convert_to_lossy_text()
        ),
        _ => "no array or string given".to_string(),
    }
}

/// A set operation whose arguments end with callbacks.
fn compute_callback_set_operation(
    native_context: &mut dyn NativeContext,
    set_compare: SetCompare,
    is_intersection: bool,
    has_value_callback: bool,
    has_key_callback: bool,
) -> NativeResult {
    let callback_count = usize::from(has_value_callback) + usize::from(has_key_callback);
    let (other_items, mut callback_items) =
        split_callback_arguments(native_context, callback_count)?;
    let key_callback = has_key_callback.then(|| callback_items.pop()).flatten();
    let value_callback = has_value_callback.then(|| callback_items.pop()).flatten();
    let first_array = native_context.read_array_argument(0);
    let mut has_warned_bool = false;
    let mut result_array = PhpArray::create_empty();
    for (array_key, element_value) in first_array.iterate_entry_items() {
        let element_value = element_value.resolve_reference();
        let mut found_in_all = true;
        let mut found_in_any = false;
        for other_array in &other_items {
            let mut is_found = false;
            for (other_key, other_value) in other_array.iterate_entry_items() {
                let key_matches = match set_compare {
                    SetCompare::ValueString => true,
                    _ => match &key_callback {
                        Some(key_callback) => {
                            call_compare_callback(
                                native_context,
                                key_callback,
                                &convert_key_to_value(&array_key),
                                &convert_key_to_value(&other_key),
                                &mut has_warned_bool,
                            )? == 0
                        }
                        None => array_key == other_key,
                    },
                };
                if !key_matches {
                    continue;
                }
                let value_matches = match set_compare {
                    SetCompare::KeyOnly => true,
                    _ => match &value_callback {
                        Some(value_callback) => {
                            call_compare_callback(
                                native_context,
                                value_callback,
                                &element_value,
                                &other_value.resolve_reference(),
                                &mut has_warned_bool,
                            )? == 0
                        }
                        None => {
                            let element_text = native_context.convert_to_string(&element_value)?;
                            let other_text = native_context
                                .convert_to_string(&other_value.resolve_reference())?;
                            element_text.get_byte_slice() == other_text.get_byte_slice()
                        }
                    },
                };
                if value_matches {
                    is_found = true;
                    break;
                }
            }
            found_in_all &= is_found;
            found_in_any |= is_found;
        }
        if (is_intersection && found_in_all) || (!is_intersection && !found_in_any) {
            result_array.set_value(array_key, element_value);
        }
    }
    Ok(PhpValue::Array(result_array))
}

pub fn run_array_diff(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_set_operation(native_context, SetCompare::ValueString, false, None, None)
}

pub fn run_array_diff_key(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_set_operation(native_context, SetCompare::KeyOnly, false, None, None)
}

pub fn run_array_diff_assoc(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_set_operation(native_context, SetCompare::KeyAndValue, false, None, None)
}

pub fn run_array_intersect(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_set_operation(native_context, SetCompare::ValueString, true, None, None)
}

pub fn run_array_intersect_key(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_set_operation(native_context, SetCompare::KeyOnly, true, None, None)
}

pub fn run_array_intersect_assoc(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_set_operation(native_context, SetCompare::KeyAndValue, true, None, None)
}

pub fn run_array_udiff(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_callback_set_operation(native_context, SetCompare::ValueString, false, true, false)
}

pub fn run_array_diff_ukey(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_callback_set_operation(native_context, SetCompare::KeyOnly, false, false, true)
}

pub fn run_array_diff_uassoc(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_callback_set_operation(native_context, SetCompare::KeyAndValue, false, false, true)
}

pub fn run_array_udiff_assoc(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_callback_set_operation(native_context, SetCompare::KeyAndValue, false, true, false)
}

pub fn run_array_udiff_uassoc(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_callback_set_operation(native_context, SetCompare::KeyAndValue, false, true, true)
}

pub fn run_array_uintersect(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_callback_set_operation(native_context, SetCompare::ValueString, true, true, false)
}

pub fn run_array_intersect_ukey(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_callback_set_operation(native_context, SetCompare::KeyOnly, true, false, true)
}

pub fn run_array_intersect_uassoc(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_callback_set_operation(native_context, SetCompare::KeyAndValue, true, false, true)
}

pub fn run_array_uintersect_assoc(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_callback_set_operation(native_context, SetCompare::KeyAndValue, true, true, false)
}

pub fn run_array_uintersect_uassoc(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_callback_set_operation(native_context, SetCompare::KeyAndValue, true, true, true)
}

/// `array_sum()` and `array_product()`: `+` or `*` over the elements,
/// skipping (with a warning) what can't be added.
fn fold_numbers(
    native_context: &mut dyn NativeContext,
    arithmetic_operator: ArithmeticOperator,
) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let mut total_value = PhpValue::Int(if arithmetic_operator == ArithmeticOperator::Add {
        0
    } else {
        1
    });
    let operation_word = if arithmetic_operator == ArithmeticOperator::Add {
        "Addition"
    } else {
        "Multiplication"
    };
    for (_, element_value) in source_array.iterate_entry_items() {
        let element_value = element_value.resolve_reference();
        let operand_value = match &element_value {
            PhpValue::Array(_) | PhpValue::Object(_) => {
                native_context.report_warning(&format!(
                    "{operation_word} is not supported on type {}",
                    match &element_value {
                        PhpValue::Array(_) => "array".to_string(),
                        PhpValue::Object(object_handle) => object_handle.get_display_class_name(),
                        _ => String::new(),
                    }
                ));
                continue;
            }
            // php-src adds a resource's id, for compatibility, after the
            // warning.
            PhpValue::Resource(resource_handle) => {
                total_value = native_context.apply_arithmetic(
                    arithmetic_operator,
                    &total_value,
                    &PhpValue::Int(resource_handle.get_resource_id()),
                )?;
                native_context.report_warning(&format!(
                    "{operation_word} is not supported on type resource"
                ));
                continue;
            }
            other_value => other_value.clone(),
        };
        total_value =
            native_context.apply_arithmetic(arithmetic_operator, &total_value, &operand_value)?;
    }
    Ok(total_value)
}

pub fn run_array_sum(native_context: &mut dyn NativeContext) -> NativeResult {
    fold_numbers(native_context, ArithmeticOperator::Add)
}

pub fn run_array_product(native_context: &mut dyn NativeContext) -> NativeResult {
    fold_numbers(native_context, ArithmeticOperator::Multiply)
}

/// `array_column(array $array, int|string|null $column_key, int|string|null $index_key = null): array`
pub fn run_array_column(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let column_key = native_context.read_argument(1);
    let index_key = native_context.read_argument(2);
    let mut result_array = PhpArray::create_empty();
    for (_, row_value) in source_array.iterate_entry_items() {
        let row_value = row_value.resolve_reference();
        let column_value = match &column_key {
            PhpValue::Null => Some(row_value.clone()),
            column_key => fetch_column_value(native_context, &row_value, column_key)?,
        };
        let Some(column_value) = column_value else {
            continue;
        };
        let index_value = match &index_key {
            PhpValue::Null => None,
            index_key => fetch_column_value(native_context, &row_value, index_key)?,
        };
        match index_value {
            Some(index_value) => {
                let array_key = native_context.convert_to_array_key(&index_value)?;
                result_array.set_value(array_key, column_value);
            }
            None => {
                let _ = result_array.push_value(column_value);
            }
        }
    }
    Ok(PhpValue::Array(result_array))
}

fn fetch_column_value(
    native_context: &mut dyn NativeContext,
    row_value: &PhpValue,
    column_key: &PhpValue,
) -> Result<Option<PhpValue>, NativeError> {
    match row_value {
        PhpValue::Array(row_array) => {
            let array_key = match column_key {
                PhpValue::Int(int_key) => ArrayKey::Int(*int_key),
                PhpValue::String(string_key) => ArrayKey::create_from_string(string_key.clone()),
                _ => return Ok(None),
            };
            Ok(row_array
                .get_value(&array_key)
                .map(PhpValue::resolve_reference))
        }
        PhpValue::Object(object_handle) => {
            let property_name = native_context.convert_to_string(column_key)?;
            if let Some(property_value) = object_handle.read_property(&property_name)
                && !matches!(property_value, PhpValue::Uninitialized)
            {
                return Ok(Some(property_value.resolve_reference()));
            }
            // A property an internal class's handlers compute
            // (`ZipArchive::$lastId`).
            if let Some(native_payload) = object_handle.get_native_payload()
                && let Some(property_value) = native_payload.read_missing_property(&property_name)
            {
                return Ok(Some(property_value));
            }
            if native_context.has_method(object_handle, "__isset") {
                let isset_value = native_context.call_method(
                    object_handle,
                    "__isset",
                    vec![PhpValue::String(property_name.clone())],
                )?;
                if native_context.convert_to_bool(&isset_value)
                    && native_context.has_method(object_handle, "__get")
                {
                    return Ok(Some(native_context.call_method(
                        object_handle,
                        "__get",
                        vec![PhpValue::String(property_name)],
                    )?));
                }
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// `array_chunk(array $array, int $length, bool $preserve_keys = false): array`
pub fn run_array_chunk(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let chunk_length = native_context.read_int_argument(1);
    let preserve_keys = native_context.read_bool_argument(2);
    if chunk_length < 1 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "length",
            "must be greater than 0",
        ));
    }
    let entry_items = collect_entry_items(&source_array);
    let chunk_items: Vec<PhpValue> = entry_items
        .chunks(chunk_length as usize)
        .map(|chunk_slice| {
            PhpValue::Array(if preserve_keys {
                build_array(chunk_slice.to_vec())
            } else {
                PhpArray::create_list(
                    chunk_slice
                        .iter()
                        .map(|(_, element_value)| element_value.clone())
                        .collect(),
                )
            })
        })
        .collect();
    Ok(PhpValue::Array(PhpArray::create_list(chunk_items)))
}

/// `array_pad(array $array, int $length, mixed $value): array`
pub fn run_array_pad(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let target_length = native_context.read_int_argument(1);
    let pad_value = native_context.read_argument(2);
    let pad_count =
        (target_length.unsigned_abs() as usize).saturating_sub(source_array.get_length());
    if pad_count == 0 {
        return Ok(PhpValue::Array(source_array));
    }
    if target_length.unsigned_abs() >= 1 << 27 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "length",
            "must not exceed the maximum allowed array size",
        ));
    }
    let mut entry_items = collect_entry_items(&source_array);
    let pad_items = std::iter::repeat_n((ArrayKey::Int(0), pad_value), pad_count);
    if target_length > 0 {
        entry_items.extend(pad_items);
    } else {
        entry_items.splice(0..0, pad_items);
    }
    Ok(PhpValue::Array(renumber_entry_items(entry_items)))
}

/// `array_count_values(array $array): array`
pub fn run_array_count_values(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let mut result_array = PhpArray::create_empty();
    for (_, element_value) in source_array.iterate_entry_items() {
        let array_key = match element_value.resolve_reference() {
            PhpValue::Int(int_value) => ArrayKey::Int(int_value),
            PhpValue::String(string_value) => ArrayKey::create_from_string(string_value),
            _ => {
                native_context
                    .report_warning("Can only count string and integer values, entry skipped");
                continue;
            }
        };
        let current_count = match result_array.get_value(&array_key) {
            Some(PhpValue::Int(current_count)) => *current_count,
            _ => 0,
        };
        result_array.set_value(array_key, PhpValue::Int(current_count + 1));
    }
    Ok(PhpValue::Array(result_array))
}

/// `array_change_key_case(array $array, int $case = CASE_LOWER): array`
pub fn run_array_change_key_case(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let to_upper = native_context.read_int_argument(1) != 0;
    let mut result_array = PhpArray::create_empty();
    for (array_key, element_value) in source_array.iterate_entry_items() {
        let new_key = match array_key {
            ArrayKey::String(string_key) => ArrayKey::String(PhpString::from(if to_upper {
                string_key.get_byte_slice().to_ascii_uppercase()
            } else {
                string_key.get_byte_slice().to_ascii_lowercase()
            })),
            int_key => int_key,
        };
        result_array.set_value(new_key, element_value.clone());
    }
    Ok(PhpValue::Array(result_array))
}

/// `range(string|int|float $start, string|int|float $end, int|float $step = 1): array`
pub fn run_range(native_context: &mut dyn NativeContext) -> NativeResult {
    let start_value = native_context.read_argument(0);
    let end_value = native_context.read_argument(1);
    let step_value = native_context.read_argument(2);
    let mut step_number = match &step_value {
        PhpValue::Int(int_step) => *int_step as f64,
        PhpValue::Float(float_step) => *float_step,
        _ => 1.0,
    };
    let is_float_step =
        matches!(step_value, PhpValue::Float(float_step) if float_step.fract() != 0.0);
    if step_number.is_nan() || step_number.is_infinite() {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "step",
            "must be a finite number, INF provided",
        ));
    }
    // Single-byte strings make a range of characters.
    let as_character = |range_value: &PhpValue| match range_value {
        PhpValue::String(string_value) if string_value.get_length() == 1 => {
            Some(string_value.get_byte_slice()[0])
        }
        _ => None,
    };
    if let (Some(start_byte), Some(end_byte)) =
        (as_character(&start_value), as_character(&end_value))
        && !is_float_step
    {
        if step_number < 0.0 {
            step_number = -step_number;
        }
        let byte_step = (step_number as i64).max(1);
        let mut character_items = Vec::new();
        if start_byte <= end_byte {
            let mut current_byte = i64::from(start_byte);
            while current_byte <= i64::from(end_byte) {
                character_items.push(make_string_value(&[current_byte as u8]));
                current_byte += byte_step;
            }
        } else {
            let mut current_byte = i64::from(start_byte);
            while current_byte >= i64::from(end_byte) {
                character_items.push(make_string_value(&[current_byte as u8]));
                current_byte -= byte_step;
            }
        }
        return Ok(PhpValue::Array(PhpArray::create_list(character_items)));
    }
    let read_number =
        |native_context: &mut dyn NativeContext, range_value: &PhpValue| -> (f64, bool) {
            match range_value {
                PhpValue::Int(int_value) => (*int_value as f64, false),
                PhpValue::Float(float_value) => (*float_value, true),
                PhpValue::String(string_value) if string_value.is_empty() => (0.0, false),
                other_value => {
                    let float_value = native_context.convert_to_float(other_value);
                    (float_value, float_value.fract() != 0.0)
                }
            }
        };
    let (start_number, start_is_float) = read_number(native_context, &start_value);
    let (end_number, end_is_float) = read_number(native_context, &end_value);
    if step_number < 0.0 {
        step_number = -step_number;
    }
    let use_float = start_is_float || end_is_float || is_float_step;
    if step_number == 0.0 {
        return Err(native_context.create_argument_error("ValueError", 3, "step", "cannot be 0"));
    }
    let span = (end_number - start_number).abs();
    if span / step_number > (1 << 27) as f64 {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "step",
            "must not exceed the specified range",
        ));
    }
    let element_count = (span / step_number).floor() as i64 + 1;
    let direction = if end_number >= start_number {
        1.0
    } else {
        -1.0
    };
    // php-src allocates the whole array first, failing at `memory_limit`.
    let list_size = (element_count as usize).saturating_mul(std::mem::size_of::<PhpValue>());
    if !allocation_counter::reserve_memory_room(list_size) {
        return Ok(PhpValue::Null);
    }
    let mut value_items = Vec::with_capacity(element_count as usize);
    for element_index in 0..element_count {
        let current_number = start_number + direction * element_index as f64 * step_number;
        value_items.push(if use_float {
            PhpValue::Float(current_number)
        } else {
            PhpValue::Int(current_number as i64)
        });
    }
    Ok(PhpValue::Array(PhpArray::create_list(value_items)))
}

/// `array_rand(array $array, int $num = 1): int|string|array`
pub fn run_array_rand(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let pick_count = native_context.read_int_argument(1);
    nphp_ext_random::pick_array_keys(native_context, &source_array, pick_count, true)
}

/// `shuffle(array &$array): true`
pub fn run_shuffle(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let value_items: Vec<PhpValue> = source_array
        .iterate_entry_items()
        .map(|(_, element_value)| element_value.clone())
        .collect();
    let shuffled_items = nphp_ext_random::shuffle_value_items(native_context, value_items, true)?;
    native_context
        .write_reference_argument(0, PhpValue::Array(PhpArray::create_list(shuffled_items)));
    Ok(PhpValue::Bool(true))
}

/// `current()`, `key()`, `next()`, `prev()`, `reset()` and `end()`: the
/// internal pointer.
fn read_pointer_entry(native_context: &mut dyn NativeContext, want_key: bool) -> NativeResult {
    let pointed_value = native_context.read_argument(0);
    let pointed_array = match pointed_value {
        PhpValue::Array(pointed_array) => pointed_array,
        PhpValue::Object(object_handle) => {
            native_context.report_deprecation(&format!(
                "Calling {}() on an object is deprecated",
                native_context.get_function_name()
            ));
            object_handle.get_property_table()
        }
        _ => return Ok(PhpValue::Bool(false)),
    };
    Ok(match pointed_array.get_current_entry() {
        Some((array_key, _)) if want_key => convert_key_to_value(&array_key),
        Some((_, element_value)) => element_value.resolve_reference(),
        None if want_key => PhpValue::Null,
        None => PhpValue::Bool(false),
    })
}

pub fn run_current(native_context: &mut dyn NativeContext) -> NativeResult {
    read_pointer_entry(native_context, false)
}

pub fn run_key(native_context: &mut dyn NativeContext) -> NativeResult {
    read_pointer_entry(native_context, true)
}

#[derive(Clone, Copy)]
enum PointerMove {
    Forward,
    Backward,
    Reset,
    End,
}

fn move_pointer(native_context: &mut dyn NativeContext, pointer_move: PointerMove) -> NativeResult {
    if let PhpValue::Object(_) = native_context.read_argument(0) {
        native_context.report_deprecation(&format!(
            "Calling {}() on an object is deprecated",
            native_context.get_function_name()
        ));
        return Ok(PhpValue::Bool(false));
    }
    let mut current_value = PhpValue::Bool(false);
    native_context.update_reference_argument(0, &mut |slot_value| {
        let PhpValue::Array(pointed_array) = slot_value else {
            return;
        };
        match pointer_move {
            PointerMove::Forward => pointed_array.move_pointer_forward(),
            PointerMove::Backward => pointed_array.move_pointer_backward(),
            PointerMove::Reset => pointed_array.reset_pointer(),
            PointerMove::End => pointed_array.move_pointer_to_end(),
        }
        current_value = pointed_array
            .get_current_entry()
            .map_or(PhpValue::Bool(false), |(_, element_value)| {
                element_value.resolve_reference()
            });
    });
    Ok(current_value)
}

pub fn run_next(native_context: &mut dyn NativeContext) -> NativeResult {
    move_pointer(native_context, PointerMove::Forward)
}

pub fn run_prev(native_context: &mut dyn NativeContext) -> NativeResult {
    move_pointer(native_context, PointerMove::Backward)
}

pub fn run_reset(native_context: &mut dyn NativeContext) -> NativeResult {
    move_pointer(native_context, PointerMove::Reset)
}

pub fn run_end(native_context: &mut dyn NativeContext) -> NativeResult {
    move_pointer(native_context, PointerMove::End)
}

/// `array_multisort(&$array, &...$rest): bool`: sorts the first array,
/// and the others in the same order; flags (`SORT_DESC`, `SORT_STRING`,
/// ...) may follow each array.
pub fn run_array_multisort(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut column_items: Vec<(PhpArray, i64, i64, Option<usize>)> = Vec::new();
    let first_value = native_context.read_argument(0);
    let PhpValue::Array(first_array) = first_value else {
        return Err(native_context.create_argument_error(
            "TypeError",
            1,
            "array",
            &format!(
                "must be an array or a sort flag, {} given",
                first_value.get_type_name()
            ),
        ));
    };
    column_items.push((first_array, 4, SORT_REGULAR, Some(0)));
    if let PhpValue::Array(rest_array) = native_context.read_argument(1) {
        for (rest_index, (_, rest_value)) in rest_array.iterate_entry_items().enumerate() {
            match rest_value.resolve_reference() {
                PhpValue::Array(column_array) => {
                    column_items.push((column_array, 4, SORT_REGULAR, Some(rest_index + 1)))
                }
                PhpValue::Int(flag_value) => {
                    let Some(last_column) = column_items.last_mut() else {
                        continue;
                    };
                    if flag_value == 3 || flag_value == 4 {
                        last_column.1 = flag_value;
                    } else {
                        last_column.2 = flag_value;
                    }
                }
                other_value => {
                    return Err(NativeError::create_type_error(format!(
                        "array_multisort(): Argument #{} must be an array or a sort flag, {} given",
                        rest_index + 2,
                        other_value.get_type_name()
                    )));
                }
            }
        }
    }
    let row_count = column_items[0].0.get_length();
    if column_items
        .iter()
        .any(|column_item| column_item.0.get_length() != row_count)
    {
        return Err(NativeError::create_value_error(
            "Array sizes are inconsistent",
        ));
    }
    let column_values: Vec<Vec<(ArrayKey, PhpValue)>> = column_items
        .iter()
        .map(|column_item| collect_entry_items(&column_item.0))
        .collect();
    let mut entry_items: Vec<SortEntry<usize>> = (0..row_count)
        .map(|row_index| SortEntry {
            sort_item: row_index,
            original_position: row_index,
        })
        .collect();
    let mut compare_entry = |left_entry: &SortEntry<usize>,
                             right_entry: &SortEntry<usize>|
     -> Result<i32, NativeError> {
        for (column_index, column_item) in column_items.iter().enumerate() {
            let compare_result = compare_by_flags(
                native_context,
                &column_values[column_index][left_entry.sort_item].1,
                &column_values[column_index][right_entry.sort_item].1,
                column_item.2,
            )?;
            if compare_result != 0 {
                return Ok(if column_item.1 == 3 {
                    -compare_result
                } else {
                    compare_result
                });
            }
        }
        Ok(
            if left_entry.original_position > right_entry.original_position {
                1
            } else {
                -1
            },
        )
    };
    sort_entry_items(&mut entry_items, &mut compare_entry)?;
    for (column_index, column_item) in column_items.iter().enumerate() {
        let sorted_items: Vec<(ArrayKey, PhpValue)> = entry_items
            .iter()
            .map(|sort_entry| column_values[column_index][sort_entry.sort_item].clone())
            .collect();
        let sorted_array = renumber_entry_items(sorted_items);
        match column_item.3 {
            Some(0) => native_context.write_reference_argument(0, PhpValue::Array(sorted_array)),
            Some(rest_position) => {
                // A by-reference variadic argument: the element is a reference.
                if let PhpValue::Array(rest_array) = native_context.read_argument(1)
                    && let Some((_, PhpValue::Reference(rest_reference))) = rest_array
                        .iterate_entry_items()
                        .nth(rest_position - 1)
                        .map(|(array_key, element_value)| (array_key, element_value.clone()))
                {
                    rest_reference.set_value(PhpValue::Array(sorted_array));
                }
            }
            None => {}
        }
    }
    Ok(PhpValue::Bool(true))
}
