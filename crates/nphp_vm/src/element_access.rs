//! Reading and writing array elements and string offsets.
//!
//! - [`fetch_dimension`] reads `container[key]`, with PHP's warnings
//!   ("Undefined array key", "Trying to access array offset on null",
//!   "Uninitialized string offset") or quietly for `isset()` and `??`;
//! - [`modify_path`] walks `$a['x'][0][]` for writing, creating arrays on
//!   the way (a null or unset variable becomes an array), and hands the
//!   final element, or string offset, to an action;
//! - [`unset_path`] is `unset($a['x'][0])`;
//! - both stop at an object (an `ArrayAccess` element) and say where, so
//!   the runner can call its `offsetGet()`, `offsetSet()` and
//!   `offsetUnset()`;
//! - [`convert_to_array_key`] turns a value into an array key (`"7"` is
//!   7, `true` is 1, `1.5` is 1 with a deprecation, null is `""` with a
//!   deprecation).

use nphp_compiler::bytecode::FetchMode;
use nphp_runtime::float_format::format_float;
use nphp_runtime::numeric_string::{NumericValue, parse_numeric_string};
use nphp_runtime::php_value::EngineCopy;
use nphp_runtime::value_conversion::check_float_fits_int;
use nphp_runtime::{ArrayKey, ObjectHandle, PhpArray, PhpString, PhpValue, RuntimeDiagnostic};

use crate::value_operation::ThrownError;

/// One step of a path being written: `[]` or `[key]` with the key's value.
#[derive(Debug, Clone)]
pub enum PathKey {
    Append,
    Key(PhpValue),
}

/// The place a write reaches.
pub enum PathElement<'element> {
    /// An array element; `was_missing` is true when it was just created
    /// (so read-modify-write operations warn "Undefined array key").
    Value {
        element_value: &'element mut PhpValue,
        was_missing: bool,
        missing_key: Option<ArrayKey>,
    },
    /// A byte of a string (`$s[1] = 'x'`).
    StringOffset {
        string_value: &'element mut PhpString,
        string_offset: i64,
    },
}

/// Where a path write or unset ended.
pub enum PathOutcome<R> {
    /// The action ran (or the unset was done) and gave this.
    Done(R),
    /// The path reached an object: the keys from `key_index` on are its
    /// to handle (`$o[k]` is `$o->offsetSet(k, ...)`).
    ObjectReached {
        object_handle: ObjectHandle,
        key_index: usize,
    },
}

/// The action applied to the element a path reaches.
pub type ElementAction<'action, R> =
    dyn FnMut(PathElement<'_>, &mut Vec<RuntimeDiagnostic>) -> Result<R, ThrownError> + 'action;

/// Turns a value into an array key, as `$array[$key]` does.
pub fn convert_to_array_key(
    key_value: &PhpValue,
    container_type: &str,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<ArrayKey, ThrownError> {
    Ok(match key_value.resolve_reference() {
        PhpValue::Int(int_key) => ArrayKey::Int(int_key),
        PhpValue::String(string_key) => ArrayKey::create_from_string(string_key),
        PhpValue::Bool(bool_key) => ArrayKey::Int(i64::from(bool_key)),
        PhpValue::Null => {
            diagnostic_items.push(RuntimeDiagnostic::create_deprecation(
                "Using null as an array offset is deprecated, use an empty string instead",
            ));
            ArrayKey::String(PhpString::create_empty())
        }
        PhpValue::Float(float_key) => ArrayKey::Int(convert_float_key(float_key, diagnostic_items)),
        PhpValue::Resource(resource_handle) => {
            let resource_id = resource_handle.get_resource_id();
            diagnostic_items.push(RuntimeDiagnostic::create_warning(format!(
                "Resource ID#{resource_id} used as offset, casting to integer ({resource_id})"
            )));
            ArrayKey::Int(resource_id)
        }
        other_value => {
            return Err(ThrownError::create_error(
                "TypeError",
                format!(
                    "Cannot access offset of type {} on {container_type}",
                    other_value.get_type_name()
                ),
            ));
        }
    })
}

/// A float used as a key or offset: truncated, with a deprecation when it
/// has a fraction.
fn convert_float_key(float_key: f64, diagnostic_items: &mut Vec<RuntimeDiagnostic>) -> i64 {
    if float_key.is_finite() && check_float_fits_int(float_key) {
        let int_key = float_key as i64;
        if int_key as f64 != float_key {
            diagnostic_items.push(RuntimeDiagnostic::create_deprecation(format!(
                "Implicit conversion from float {} to int loses precision",
                format_float(float_key, -1)
            )));
        }
        int_key
    } else {
        nphp_runtime::value_conversion::convert_float_to_int(float_key, diagnostic_items)
    }
}

/// Reads `container[key]`.
pub fn fetch_dimension(
    container_value: &PhpValue,
    key_value: &PhpValue,
    fetch_mode: FetchMode,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<PhpValue, ThrownError> {
    // `Write` reads the object of `$a['k']->p = v`: no warnings either.
    let is_quiet = matches!(
        fetch_mode,
        FetchMode::Quiet | FetchMode::Write | FetchMode::IssetCheck | FetchMode::EmptyCheck
    );
    // The value in a reference is the engine's copy (php-src reads it in
    // place): it isn't a possible root when it goes.
    let resolved_copy;
    let resolved_value = match container_value {
        PhpValue::Reference(container_reference) => {
            resolved_copy = EngineCopy::create_copy(container_reference.get_value());
            resolved_copy.get_value()
        }
        plain_value => plain_value,
    };
    match resolved_value {
        PhpValue::Array(array_value) => {
            let array_key = if is_quiet {
                convert_to_array_key(key_value, "array", diagnostic_items).map_err(|_| {
                    ThrownError::create_error(
                        "TypeError",
                        format!(
                            "Cannot access offset of type {} in isset or empty",
                            key_value.get_type_name()
                        ),
                    )
                })?
            } else {
                convert_to_array_key(key_value, "array", diagnostic_items)?
            };
            match array_value.get_value(&array_key) {
                Some(element_value) => Ok(element_value.resolve_reference()),
                None => {
                    if !is_quiet {
                        diagnostic_items.push(make_undefined_key_warning(&array_key));
                    }
                    Ok(PhpValue::Null)
                }
            }
        }
        PhpValue::String(string_value) => {
            if fetch_mode == FetchMode::Destructure {
                diagnostic_items.push(RuntimeDiagnostic::create_warning(
                    "Cannot use string as array",
                ));
                return Ok(PhpValue::Null);
            }
            let Some(string_offset) = read_string_offset(key_value, is_quiet, diagnostic_items)?
            else {
                return Ok(PhpValue::Null);
            };
            let string_byte_slice = string_value.get_byte_slice();
            let byte_index = if string_offset < 0 {
                string_offset + string_byte_slice.len() as i64
            } else {
                string_offset
            };
            if byte_index < 0 || byte_index >= string_byte_slice.len() as i64 {
                if is_quiet {
                    return Ok(PhpValue::Null);
                }
                diagnostic_items.push(RuntimeDiagnostic::create_warning(format!(
                    "Uninitialized string offset {string_offset}"
                )));
                return Ok(PhpValue::String(PhpString::create_empty()));
            }
            Ok(PhpValue::String(PhpString::from(
                &string_byte_slice[byte_index as usize..byte_index as usize + 1],
            )))
        }
        PhpValue::Null => Ok(match fetch_mode {
            FetchMode::Read => {
                diagnostic_items.push(RuntimeDiagnostic::create_warning(
                    "Trying to access array offset on null",
                ));
                PhpValue::Null
            }
            FetchMode::Quiet
            | FetchMode::Destructure
            | FetchMode::Write
            | FetchMode::IssetCheck
            | FetchMode::EmptyCheck => PhpValue::Null,
        }),
        // The runner calls `offsetGet()` on an `ArrayAccess` object
        // itself; this is any other object.
        PhpValue::Object(object_handle) => Err(ThrownError::create_error(
            "Error",
            format!(
                "Cannot use object of type {} as array",
                object_handle.get_display_class_name()
            ),
        )),
        scalar_value => {
            match fetch_mode {
                FetchMode::Read => {
                    diagnostic_items.push(RuntimeDiagnostic::create_warning(format!(
                        "Trying to access array offset on {}",
                        get_value_word(scalar_value)
                    )))
                }
                FetchMode::Destructure => diagnostic_items.push(RuntimeDiagnostic::create_warning(
                    format!("Cannot use {} as array", scalar_value.get_type_name()),
                )),
                FetchMode::Quiet
                | FetchMode::Write
                | FetchMode::IssetCheck
                | FetchMode::EmptyCheck => {}
            }
            Ok(PhpValue::Null)
        }
    }
}

/// Walks `root[key1][key2]...` for writing and applies `element_action`
/// to the place it reaches. Null containers (and unset variables, passed
/// as null) become arrays; `false` does too, with a deprecation.
///
/// When the element reached is a reference, the action gets the value
/// inside it, unless `keep_final_reference` is set (to bind or take the
/// reference itself).
///
/// An object on the way stops the walk: [`PathOutcome::ObjectReached`]
/// gives it and the keys it still has to handle.
pub fn modify_path<R>(
    root_value: &mut PhpValue,
    path_key_items: &[PathKey],
    keep_final_reference: bool,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
    element_action: &mut ElementAction<'_, R>,
) -> Result<PathOutcome<R>, ThrownError> {
    modify_path_from(
        root_value,
        path_key_items,
        0,
        keep_final_reference,
        diagnostic_items,
        element_action,
    )
}

/// [`modify_path`] from the key at `key_index`.
fn modify_path_from<R>(
    root_value: &mut PhpValue,
    path_key_items: &[PathKey],
    key_index: usize,
    keep_final_reference: bool,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
    element_action: &mut ElementAction<'_, R>,
) -> Result<PathOutcome<R>, ThrownError> {
    if let PhpValue::Reference(php_reference) = root_value {
        let php_reference = php_reference.clone();
        return php_reference.update_value(|inner_value| {
            modify_path_from(
                inner_value,
                path_key_items,
                key_index,
                keep_final_reference,
                diagnostic_items,
                element_action,
            )
        });
    }
    let Some((first_key, rest_key_items)) = path_key_items[key_index..].split_first() else {
        return element_action(
            PathElement::Value {
                element_value: root_value,
                was_missing: false,
                missing_key: None,
            },
            diagnostic_items,
        )
        .map(PathOutcome::Done);
    };
    match root_value {
        PhpValue::Null => *root_value = PhpValue::Array(PhpArray::create_empty()),
        PhpValue::Bool(false) => {
            diagnostic_items.push(RuntimeDiagnostic::create_deprecation(
                "Automatic conversion of false to array is deprecated",
            ));
            *root_value = PhpValue::Array(PhpArray::create_empty());
        }
        PhpValue::String(string_value) => {
            if !rest_key_items.is_empty() {
                // The offset is still read first, with its warnings.
                if let PathKey::Key(key_value) = first_key {
                    read_string_offset(key_value, false, diagnostic_items)?;
                }
                return Err(ThrownError::create_error(
                    "Error",
                    "Cannot use string offset as an array",
                ));
            }
            let PathKey::Key(key_value) = first_key else {
                return Err(ThrownError::create_error(
                    "Error",
                    "[] operator not supported for strings",
                ));
            };
            let string_offset =
                read_string_offset(key_value, false, diagnostic_items)?.unwrap_or(0);
            return element_action(
                PathElement::StringOffset {
                    string_value,
                    string_offset,
                },
                diagnostic_items,
            )
            .map(PathOutcome::Done);
        }
        PhpValue::Array(_) => {}
        PhpValue::Object(object_handle) => {
            return Ok(PathOutcome::ObjectReached {
                object_handle: object_handle.clone(),
                key_index,
            });
        }
        _ => {
            return Err(ThrownError::create_error(
                "Error",
                "Cannot use a scalar value as an array",
            ));
        }
    }
    let PhpValue::Array(array_value) = root_value else {
        unreachable!("converted to an array above");
    };
    let (element_key, was_missing, should_warn_missing) = match first_key {
        PathKey::Append => {
            let next_index = array_value.push_value(PhpValue::Null).map_err(|_| {
                ThrownError::create_error(
                    "Error",
                    "Cannot add element to the array as the next element is already occupied",
                )
            })?;
            (ArrayKey::Int(next_index), true, false)
        }
        PathKey::Key(key_value) => {
            let array_key = convert_to_array_key(key_value, "array", diagnostic_items)?;
            let was_missing = !array_value.contains_key(&array_key);
            if was_missing {
                array_value.set_value(array_key.clone(), PhpValue::Null);
            }
            (array_key, was_missing, was_missing)
        }
    };
    let element_value = array_value
        .get_value_mut(&element_key)
        .expect("the element exists: it was found or just added");
    if rest_key_items.is_empty() {
        if !keep_final_reference && let PhpValue::Reference(element_reference) = element_value {
            let element_reference = element_reference.clone();
            return element_reference
                .update_value(|inner_value| {
                    element_action(
                        PathElement::Value {
                            element_value: inner_value,
                            was_missing,
                            missing_key: None,
                        },
                        diagnostic_items,
                    )
                })
                .map(PathOutcome::Done);
        }
        return element_action(
            PathElement::Value {
                element_value,
                was_missing,
                missing_key: should_warn_missing.then_some(element_key),
            },
            diagnostic_items,
        )
        .map(PathOutcome::Done);
    }
    modify_path_from(
        element_value,
        path_key_items,
        key_index + 1,
        keep_final_reference,
        diagnostic_items,
        element_action,
    )
}

/// `unset(root[key1][key2]...)`. An object on the way stops it, as in
/// [`modify_path`].
pub fn unset_path(
    root_value: &mut PhpValue,
    path_key_items: &[PathKey],
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<PathOutcome<()>, ThrownError> {
    unset_path_from(root_value, path_key_items, 0, diagnostic_items)
}

/// [`unset_path`] from the key at `key_index`.
fn unset_path_from(
    root_value: &mut PhpValue,
    path_key_items: &[PathKey],
    key_index: usize,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<PathOutcome<()>, ThrownError> {
    if let PhpValue::Reference(php_reference) = root_value {
        let php_reference = php_reference.clone();
        return php_reference.update_value(|inner_value| {
            unset_path_from(inner_value, path_key_items, key_index, diagnostic_items)
        });
    }
    let Some((first_key, rest_key_items)) = path_key_items[key_index..].split_first() else {
        return Ok(PathOutcome::Done(()));
    };
    let PathKey::Key(key_value) = first_key else {
        return Err(ThrownError::create_error(
            "Error",
            "Cannot use [] for unsetting",
        ));
    };
    match root_value {
        PhpValue::Null => Ok(PathOutcome::Done(())),
        PhpValue::Array(array_value) => {
            let array_key = convert_to_array_key(key_value, "array", diagnostic_items)?;
            if rest_key_items.is_empty() {
                let removed_value = array_value.remove_value(&array_key);
                drop(removed_value);
                return Ok(PathOutcome::Done(()));
            }
            if !array_value.contains_key(&array_key) {
                return Ok(PathOutcome::Done(()));
            }
            let element_value = array_value
                .get_value_mut(&array_key)
                .expect("checked above");
            unset_path_from(
                element_value,
                path_key_items,
                key_index + 1,
                diagnostic_items,
            )
        }
        PhpValue::Object(object_handle) => Ok(PathOutcome::ObjectReached {
            object_handle: object_handle.clone(),
            key_index,
        }),
        PhpValue::String(_) => Err(ThrownError::create_error(
            "Error",
            "Cannot unset string offsets",
        )),
        _ => Err(ThrownError::create_error(
            "Error",
            "Cannot unset offset in a non-array variable",
        )),
    }
}

/// Writes one byte of a string (`$s[1] = 'x'`): pads with spaces past the
/// end, warns for an offset before the start. Returns the assigned
/// one-byte string, or `None` when nothing was written.
pub fn assign_string_offset(
    string_value: &mut PhpString,
    string_offset: i64,
    new_text: &PhpString,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<Option<PhpString>, ThrownError> {
    let new_byte_slice = new_text.get_byte_slice();
    if new_byte_slice.is_empty() {
        return Err(ThrownError::create_error(
            "Error",
            "Cannot assign an empty string to a string offset",
        ));
    }
    let string_length = string_value.get_length() as i64;
    let byte_index = if string_offset < 0 {
        string_offset + string_length
    } else {
        string_offset
    };
    if byte_index < 0 {
        diagnostic_items.push(RuntimeDiagnostic::create_warning(format!(
            "Illegal string offset {string_offset}"
        )));
        return Ok(None);
    }
    if new_byte_slice.len() > 1 {
        diagnostic_items.push(RuntimeDiagnostic::create_warning(
            "Only the first byte will be assigned to the string offset",
        ));
    }
    let mut byte_items = string_value.get_byte_slice().to_vec();
    if byte_index >= string_length {
        // php-src extends the string with an allocation that can't fail:
        // past the hard memory limit the process ends.
        let added_size = (byte_index - string_length) as usize + 1;
        nphp_runtime::allocation_counter::reserve_required_room(added_size);
        if byte_items.try_reserve_exact(added_size).is_err() {
            nphp_runtime::allocation_counter::exit_out_of_memory();
        }
        byte_items.resize(byte_index as usize, b' ');
        byte_items.push(new_byte_slice[0]);
    } else {
        byte_items[byte_index as usize] = new_byte_slice[0];
    }
    *string_value = PhpString::from(byte_items);
    Ok(Some(PhpString::from(&new_byte_slice[..1])))
}

/// "Undefined array key 5" / "Undefined array key \"x\"".
pub fn make_undefined_key_warning(array_key: &ArrayKey) -> RuntimeDiagnostic {
    RuntimeDiagnostic::create_warning(match array_key {
        ArrayKey::Int(int_key) => format!("Undefined array key {int_key}"),
        ArrayKey::String(string_key) => {
            format!(
                "Undefined array key \"{}\"",
                string_key.convert_to_lossy_text()
            )
        }
    })
}

/// A string offset from a key value. `None` (quietly) when the key isn't
/// usable and `is_quiet` is set.
fn read_string_offset(
    key_value: &PhpValue,
    is_quiet: bool,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<Option<i64>, ThrownError> {
    Ok(Some(match key_value.resolve_reference() {
        PhpValue::Int(int_offset) => int_offset,
        PhpValue::String(string_key) => {
            match parse_numeric_string(string_key.get_byte_slice(), true) {
                Some(numeric_parse) if !numeric_parse.has_trailing_data => {
                    match numeric_parse.numeric_value {
                        NumericValue::Int(int_offset) => int_offset,
                        NumericValue::Float(_) if is_quiet => return Ok(None),
                        NumericValue::Float(_) => {
                            return Err(ThrownError::create_error(
                                "TypeError",
                                "Cannot access offset of type string on string",
                            ));
                        }
                    }
                }
                Some(numeric_parse) => {
                    if is_quiet {
                        return Ok(None);
                    }
                    diagnostic_items.push(RuntimeDiagnostic::create_warning(format!(
                        "Illegal string offset \"{}\"",
                        string_key.convert_to_lossy_text()
                    )));
                    match numeric_parse.numeric_value {
                        NumericValue::Int(int_offset) => int_offset,
                        NumericValue::Float(float_offset) => float_offset as i64,
                    }
                }
                None if is_quiet => return Ok(None),
                None => {
                    return Err(ThrownError::create_error(
                        "TypeError",
                        "Cannot access offset of type string on string",
                    ));
                }
            }
        }
        PhpValue::Float(float_offset) => {
            if is_quiet {
                convert_float_key(float_offset, diagnostic_items)
            } else {
                diagnostic_items.push(RuntimeDiagnostic::create_warning(
                    "String offset cast occurred",
                ));
                // php-src's `zend_dval_to_lval()`, without its warning: an
                // out-of-range float wraps (`PHP_INT_MAX * 2` is offset 0).
                nphp_runtime::value_conversion::convert_float_to_int(float_offset, &mut Vec::new())
            }
        }
        PhpValue::Bool(bool_offset) => {
            if !is_quiet {
                diagnostic_items.push(RuntimeDiagnostic::create_warning(
                    "String offset cast occurred",
                ));
            }
            i64::from(bool_offset)
        }
        PhpValue::Null => {
            if !is_quiet {
                diagnostic_items.push(RuntimeDiagnostic::create_warning(
                    "String offset cast occurred",
                ));
            }
            0
        }
        other_value => {
            if is_quiet {
                return Ok(None);
            }
            return Err(ThrownError::create_error(
                "TypeError",
                format!(
                    "Cannot access offset of type {} on string",
                    other_value.get_type_name()
                ),
            ));
        }
    }))
}

/// The word PHP uses for a scalar in "Trying to access array offset on
/// true".
fn get_value_word(php_value: &PhpValue) -> String {
    match php_value {
        PhpValue::Bool(true) => "true".to_string(),
        PhpValue::Bool(false) => "false".to_string(),
        other_value => other_value.get_type_name(),
    }
}
