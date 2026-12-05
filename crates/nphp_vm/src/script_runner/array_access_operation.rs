//! Objects used like arrays and counted like arrays, as PHP's standard
//! object handlers do it:
//!
//! - `$o[$k]` is `$o->offsetGet($k)`, `$o[$k] = $v` is
//!   `$o->offsetSet($k, $v)` (null for `$o[] = $v`), `unset($o[$k])` is
//!   `$o->offsetUnset($k)`;
//! - `isset($o[$k])` asks `offsetExists($k)` only; `empty($o[$k])` and
//!   `$o[$k] ?? $d` ask `offsetExists($k)`, then `offsetGet($k)` when it
//!   is true;
//! - `$o[$k] .= $v` reads with `offsetGet()` and writes with
//!   `offsetSet()`; `$o[$k]++`, `$o[$k][] = $v` and `&$o[$k]` work on
//!   what `offsetGet()` returned, so unless that is an object PHP notes
//!   "Indirect modification of overloaded element of C has no effect";
//! - `count($o)` is `$o->count()` for a `Countable`;
//! - `[...$o]` and `f(...$o)` iterate a `Traversable`.
//!
//! An object that isn't an `ArrayAccess` throws "Cannot use object of type
//! C as array".

use nphp_compiler::bytecode::FetchMode;
use nphp_runtime::value_conversion::{convert_to_bool, convert_to_int};
use nphp_runtime::{ObjectHandle, PhpValue, RuntimeDiagnostic};

use super::{CallFrame, RaisedError, ScriptRunner};
use crate::element_access::{
    ElementAction, PathElement, PathKey, PathOutcome, modify_path, unset_path,
};
use crate::value_operation::ThrownError;

/// Gets each key and value [`ScriptRunner::walk_traversable`] reads.
pub(super) type EntryVisitor<'visit, 'run> = dyn FnMut(&mut ScriptRunner<'run>, &mut CallFrame, PhpValue, PhpValue) -> Result<(), RaisedError>
    + 'visit;

/// What a write does when its path reaches an `ArrayAccess` object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ObjectPathMode {
    /// `$o[k] = v`: the action makes the new value, then `offsetSet(k, v)`.
    Assign,
    /// `$o[k] .= v`: `offsetGet(k)`, the action, then `offsetSet(k, ...)`.
    ReadModifyWrite,
    /// `$o[k]++` or `&$o[k]`: the action works on what `offsetGet(k)`
    /// returned, and the change stays there.
    Indirect,
    /// `$o[k] = &$v`: `offsetGet(k)`, then an `Error`.
    BindReference,
}

impl<'run> ScriptRunner<'run> {
    /// Calls an `ArrayAccess` method (`offsetget`, lower case) on an
    /// object, or throws "Cannot use object of type C as array".
    pub(super) fn call_array_access_method(
        &mut self,
        running_frame: Option<&mut CallFrame>,
        object_handle: &ObjectHandle,
        method_name: &[u8],
        argument_items: Vec<PhpValue>,
        call_line: u32,
    ) -> Result<PhpValue, RaisedError> {
        let object_class = self.get_object_class(object_handle);
        if !object_class.ancestor_name_set.contains(&b"arrayaccess"[..]) {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Cannot use object of type {} as array",
                    object_handle.get_display_class_name()
                ),
            )
            .into());
        }
        let Some(runtime_method) = object_class.method_map.get(method_name).cloned() else {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Call to undefined method {}::{}()",
                    object_class.get_name_text(),
                    String::from_utf8_lossy(method_name)
                ),
            )
            .into());
        };
        let pending_call = self.make_method_call(
            &runtime_method,
            Some(object_handle.clone()),
            object_class,
            argument_items,
        );
        self.run_nested_call(running_frame, pending_call, call_line)
    }

    /// `$o[$k]` read in each [`FetchMode`].
    pub(super) fn fetch_object_dimension(
        &mut self,
        current_frame: &mut CallFrame,
        object_handle: &ObjectHandle,
        key_value: &PhpValue,
        fetch_mode: FetchMode,
        line_number: u32,
    ) -> Result<PhpValue, RaisedError> {
        let key_value = key_value.resolve_reference();
        let property_handler = nphp_ext_api::find_property_handler(object_handle);
        // `isset($o[$k])` and `empty($o[$k])` on a class with its own
        // `has_dimension`.
        if let Some(check_dimension) =
            property_handler.and_then(|property_handler| property_handler.has_dimension)
            && matches!(fetch_mode, FetchMode::IssetCheck | FetchMode::EmptyCheck)
            && let Some(hook_result) =
                self.run_property_hook(Some(&mut *current_frame), |native_context| {
                    check_dimension(
                        native_context,
                        object_handle,
                        &key_value,
                        if fetch_mode == FetchMode::IssetCheck {
                            nphp_ext_api::PropertyCheckKind::IsSet
                        } else {
                            nphp_ext_api::PropertyCheckKind::NotEmpty
                        },
                    )
                })
        {
            return Ok(if hook_result? {
                PhpValue::Bool(true)
            } else {
                PhpValue::Null
            });
        }
        if fetch_mode == FetchMode::Write
            && let Some(fetch_dimension) =
                property_handler.and_then(|property_handler| property_handler.fetch_write_dimension)
            && let Some(hook_result) = self
                .run_property_hook(Some(&mut *current_frame), |native_context| {
                    fetch_dimension(native_context, object_handle, Some(&key_value))
                })
        {
            // php-src notes it for an error too (the handler gave
            // `EG(uninitialized_zval)`).
            let element_value = hook_result.as_ref().ok().cloned().unwrap_or_default();
            self.note_indirect_modification(object_handle, &element_value);
            return hook_result;
        }
        if let Some(read_dimension) =
            property_handler.and_then(|property_handler| property_handler.read_dimension)
            && let Some(hook_result) = self
                .run_property_hook(Some(&mut *current_frame), |native_context| {
                    read_dimension(native_context, object_handle, &key_value)
                })
        {
            let element_value = hook_result?;
            return Ok(match fetch_mode {
                FetchMode::IssetCheck if !matches!(element_value, PhpValue::Null) => {
                    PhpValue::Bool(true)
                }
                FetchMode::IssetCheck => PhpValue::Null,
                _ => element_value,
            });
        }
        if matches!(
            fetch_mode,
            FetchMode::Quiet | FetchMode::IssetCheck | FetchMode::EmptyCheck
        ) && let Some(native_payload) = object_handle.get_native_payload()
            && self.has_internal_methods(object_handle, &[b"offsetexists", b"offsetget"])
        {
            let mut key_diagnostic_items = Vec::new();
            let read_result = native_payload.read_element(&key_value, &mut key_diagnostic_items);
            self.diagnostic_items.extend(key_diagnostic_items);
            if let Some(read_result) = read_result {
                let element_value = read_result.map_err(|element_error| {
                    ThrownError::create_error(element_error.class_name, element_error.error_message)
                })?;
                return Ok(match (fetch_mode, element_value) {
                    (FetchMode::IssetCheck, Some(element_value))
                        if !matches!(element_value, PhpValue::Null) =>
                    {
                        PhpValue::Bool(true)
                    }
                    (FetchMode::IssetCheck, _) => PhpValue::Null,
                    (_, element_value) => element_value.unwrap_or(PhpValue::Null),
                });
            }
        }
        if matches!(
            fetch_mode,
            FetchMode::Quiet | FetchMode::IssetCheck | FetchMode::EmptyCheck
        ) {
            let exists_value = self.call_array_access_method(
                Some(&mut *current_frame),
                object_handle,
                b"offsetexists",
                vec![key_value.clone()],
                line_number,
            )?;
            let does_exist = convert_to_bool(
                &exists_value.resolve_reference(),
                &mut self.diagnostic_items,
            );
            if !does_exist {
                return Ok(PhpValue::Null);
            }
            if fetch_mode == FetchMode::IssetCheck {
                return Ok(PhpValue::Bool(true));
            }
        }
        let element_value = self.call_array_access_method(
            Some(&mut *current_frame),
            object_handle,
            b"offsetget",
            vec![key_value],
            line_number,
        )?;
        if fetch_mode == FetchMode::Write {
            self.note_indirect_modification(object_handle, &element_value);
        }
        Ok(element_value.resolve_reference())
    }

    /// Finishes a write whose path reached an `ArrayAccess` object at
    /// `key_index` (see [`ObjectPathMode`]).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish_object_path<R>(
        &mut self,
        current_frame: &mut CallFrame,
        mut object_handle: ObjectHandle,
        path_key_items: &[PathKey],
        mut key_index: usize,
        keep_final_reference: bool,
        object_path_mode: ObjectPathMode,
        element_action: &mut ElementAction<'_, R>,
        line_number: u32,
    ) -> Result<R, RaisedError> {
        loop {
            let is_last_key = key_index + 1 == path_key_items.len();
            // A class with its own `write_dimension` (php-src's handlers,
            // not `ArrayAccess`): SimpleXML.
            if let Some(property_handler) = nphp_ext_api::find_property_handler(&object_handle)
                && let Some(write_dimension) = property_handler.write_dimension
            {
                let element_key = match &path_key_items[key_index] {
                    PathKey::Append => None,
                    PathKey::Key(key_value) => Some(key_value.resolve_reference()),
                };
                if is_last_key && object_path_mode == ObjectPathMode::BindReference {
                    return Err(ThrownError::create_error(
                        "Error",
                        "Cannot assign by reference to an array dimension of an object",
                    )
                    .into());
                }
                if is_last_key
                    && matches!(
                        object_path_mode,
                        ObjectPathMode::Assign | ObjectPathMode::ReadModifyWrite
                    )
                {
                    // `$o[$k] .= $v` reads the element first.
                    let mut new_value = PhpValue::Null;
                    if object_path_mode == ObjectPathMode::ReadModifyWrite
                        && let Some(read_dimension) = property_handler.read_dimension
                        && let Some(element_key) = &element_key
                        && let Some(hook_result) =
                            self.run_property_hook(Some(&mut *current_frame), |native_context| {
                                read_dimension(native_context, &object_handle, element_key)
                            })
                    {
                        new_value = hook_result?;
                    }
                    let action_result = run_element_action(
                        &mut new_value,
                        element_action,
                        &mut self.diagnostic_items,
                    )?;
                    if let Some(hook_result) =
                        self.run_property_hook(Some(&mut *current_frame), |native_context| {
                            write_dimension(
                                native_context,
                                &object_handle,
                                element_key.as_ref(),
                                new_value,
                            )
                        })
                    {
                        hook_result?;
                    }
                    return Ok(action_result);
                }
                // Deeper in (`$o[$k]->p = $v`, `$o[$k][] = $v`), or `++`:
                // php-src's `read_dimension` with `BP_VAR_W`.
                let mut element_value =
                    if let Some(fetch_dimension) = property_handler.fetch_write_dimension {
                        self.run_property_hook(Some(&mut *current_frame), |native_context| {
                            fetch_dimension(native_context, &object_handle, element_key.as_ref())
                        })
                        .transpose()?
                        .unwrap_or(PhpValue::Null)
                    } else if let Some(read_dimension) = property_handler.read_dimension
                        && let Some(element_key) = &element_key
                    {
                        self.run_property_hook(Some(&mut *current_frame), |native_context| {
                            read_dimension(native_context, &object_handle, element_key)
                        })
                        .transpose()?
                        .unwrap_or(PhpValue::Null)
                    } else {
                        PhpValue::Null
                    };
                if !is_last_key && let PhpValue::Object(inner_object) = element_value {
                    object_handle = inner_object;
                    key_index += 1;
                    continue;
                }
                match modify_path(
                    &mut element_value,
                    &path_key_items[key_index + 1..],
                    keep_final_reference,
                    &mut self.diagnostic_items,
                    element_action,
                )? {
                    PathOutcome::Done(action_result) => return Ok(action_result),
                    PathOutcome::ObjectReached {
                        object_handle: inner_object,
                        key_index: inner_index,
                    } => {
                        object_handle = inner_object;
                        key_index += 1 + inner_index;
                        continue;
                    }
                }
            }
            // An internal class that keeps its elements itself: the rest
            // of the path works on the element in place.
            if !(is_last_key && object_path_mode == ObjectPathMode::BindReference)
                && let Some(element_store) = self.find_element_store(&object_handle)
            {
                let element_key = match &path_key_items[key_index] {
                    PathKey::Append => None,
                    PathKey::Key(key_value) => Some(key_value.resolve_reference()),
                };
                let rest_key_items = &path_key_items[key_index + 1..];
                let mut path_result = None;
                let mut key_diagnostic_items = Vec::new();
                let mut path_diagnostic_items = Vec::new();
                let update_result = element_store.update_element(
                    element_key.as_ref(),
                    &mut key_diagnostic_items,
                    &mut |element_value| {
                        path_result = Some(modify_path(
                            element_value,
                            rest_key_items,
                            keep_final_reference,
                            &mut path_diagnostic_items,
                            &mut *element_action,
                        ));
                    },
                );
                self.diagnostic_items.extend(key_diagnostic_items);
                self.diagnostic_items.extend(path_diagnostic_items);
                if let Some(update_result) = update_result {
                    update_result.map_err(|element_error| {
                        ThrownError::create_error(
                            element_error.class_name,
                            element_error.error_message,
                        )
                    })?;
                    match path_result.expect("the element was updated")? {
                        PathOutcome::Done(action_result) => return Ok(action_result),
                        PathOutcome::ObjectReached {
                            object_handle: inner_object,
                            key_index: inner_index,
                        } => {
                            object_handle = inner_object;
                            key_index += 1 + inner_index;
                            continue;
                        }
                    }
                }
            }
            let key_argument = match &path_key_items[key_index] {
                PathKey::Append => PhpValue::Null,
                PathKey::Key(key_value) => key_value.resolve_reference(),
            };
            if is_last_key && object_path_mode == ObjectPathMode::Assign {
                let mut new_value = PhpValue::Null;
                let action_result =
                    run_element_action(&mut new_value, element_action, &mut self.diagnostic_items)?;
                self.call_array_access_method(
                    Some(&mut *current_frame),
                    &object_handle,
                    b"offsetset",
                    vec![key_argument, new_value],
                    line_number,
                )?;
                return Ok(action_result);
            }
            self.returned_reference = None;
            let mut element_value = self.call_array_access_method(
                Some(&mut *current_frame),
                &object_handle,
                b"offsetget",
                vec![key_argument.clone()],
                line_number,
            )?;
            // `&offsetGet()` returned a reference: the rest of the path
            // changes the element itself.
            if let Some(reference_cell) = self.take_returned_reference(None)
                && !is_last_key
            {
                let rest_key_items = &path_key_items[key_index + 1..];
                let mut path_diagnostic_items = Vec::new();
                let path_outcome = reference_cell.update_value(|element_value| {
                    modify_path(
                        element_value,
                        rest_key_items,
                        keep_final_reference,
                        &mut path_diagnostic_items,
                        &mut *element_action,
                    )
                });
                self.diagnostic_items.extend(path_diagnostic_items);
                match path_outcome? {
                    PathOutcome::Done(action_result) => return Ok(action_result),
                    PathOutcome::ObjectReached {
                        object_handle: inner_object,
                        key_index: inner_index,
                    } => {
                        object_handle = inner_object;
                        key_index += 1 + inner_index;
                        continue;
                    }
                }
            }
            if is_last_key && object_path_mode == ObjectPathMode::ReadModifyWrite {
                let mut new_value = element_value.resolve_reference();
                let action_result =
                    run_element_action(&mut new_value, element_action, &mut self.diagnostic_items)?;
                self.call_array_access_method(
                    Some(&mut *current_frame),
                    &object_handle,
                    b"offsetset",
                    vec![key_argument, new_value],
                    line_number,
                )?;
                return Ok(action_result);
            }
            if !is_last_key && let PhpValue::Object(inner_object) = element_value {
                object_handle = inner_object;
                key_index += 1;
                continue;
            }
            self.note_indirect_modification(&object_handle, &element_value);
            if object_path_mode == ObjectPathMode::BindReference && is_last_key {
                self.flush_diagnostic_items(line_number, Some(&mut *current_frame))?;
                return Err(ThrownError::create_error(
                    "Error",
                    "Cannot assign by reference to an array dimension of an object",
                )
                .into());
            }
            // The rest of the path works on what offsetGet() returned.
            match modify_path(
                &mut element_value,
                &path_key_items[key_index + 1..],
                keep_final_reference,
                &mut self.diagnostic_items,
                element_action,
            )? {
                PathOutcome::Done(action_result) => return Ok(action_result),
                PathOutcome::ObjectReached {
                    object_handle: inner_object,
                    key_index: inner_index,
                } => {
                    object_handle = inner_object;
                    key_index += 1 + inner_index;
                }
            }
        }
    }

    /// Finishes `unset()` whose path reached an `ArrayAccess` object at
    /// `key_index`: `offsetUnset()` on the last key, `offsetGet()` on the
    /// ones before it.
    pub(super) fn finish_object_unset(
        &mut self,
        current_frame: &mut CallFrame,
        mut object_handle: ObjectHandle,
        path_key_items: &[PathKey],
        mut key_index: usize,
        line_number: u32,
    ) -> Result<(), RaisedError> {
        loop {
            let key_argument = match &path_key_items[key_index] {
                PathKey::Append => PhpValue::Null,
                PathKey::Key(key_value) => key_value.resolve_reference(),
            };
            // A class with its own `unset_dimension` (SimpleXML).
            if let Some(property_handler) = nphp_ext_api::find_property_handler(&object_handle)
                && let Some(unset_dimension) = property_handler.unset_dimension
            {
                if key_index + 1 == path_key_items.len() {
                    if let Some(hook_result) =
                        self.run_property_hook(Some(&mut *current_frame), |native_context| {
                            unset_dimension(native_context, &object_handle, &key_argument)
                        })
                    {
                        hook_result?;
                    }
                    return Ok(());
                }
                let mut element_value = match property_handler.read_dimension {
                    Some(read_dimension) => self
                        .run_property_hook(Some(&mut *current_frame), |native_context| {
                            read_dimension(native_context, &object_handle, &key_argument)
                        })
                        .transpose()?
                        .unwrap_or(PhpValue::Null),
                    None => PhpValue::Null,
                };
                if let PhpValue::Object(inner_object) = element_value {
                    object_handle = inner_object;
                    key_index += 1;
                    continue;
                }
                match unset_path(
                    &mut element_value,
                    &path_key_items[key_index + 1..],
                    &mut self.diagnostic_items,
                )? {
                    PathOutcome::Done(()) => return Ok(()),
                    PathOutcome::ObjectReached {
                        object_handle: inner_object,
                        key_index: inner_index,
                    } => {
                        object_handle = inner_object;
                        key_index += 1 + inner_index;
                        continue;
                    }
                }
            }
            if key_index + 1 < path_key_items.len()
                && let Some(element_store) = self.find_element_store(&object_handle)
            {
                let element_key = match &path_key_items[key_index] {
                    PathKey::Append => None,
                    PathKey::Key(key_value) => Some(key_value.resolve_reference()),
                };
                let rest_key_items = &path_key_items[key_index + 1..];
                let mut unset_result = None;
                let mut key_diagnostic_items = Vec::new();
                let mut path_diagnostic_items = Vec::new();
                let update_result = element_store.update_element(
                    element_key.as_ref(),
                    &mut key_diagnostic_items,
                    &mut |element_value| {
                        unset_result = Some(unset_path(
                            element_value,
                            rest_key_items,
                            &mut path_diagnostic_items,
                        ));
                    },
                );
                self.diagnostic_items.extend(key_diagnostic_items);
                self.diagnostic_items.extend(path_diagnostic_items);
                if let Some(update_result) = update_result {
                    update_result.map_err(|element_error| {
                        ThrownError::create_error(
                            element_error.class_name,
                            element_error.error_message,
                        )
                    })?;
                    match unset_result.expect("the element was updated")? {
                        PathOutcome::Done(()) => return Ok(()),
                        PathOutcome::ObjectReached {
                            object_handle: inner_object,
                            key_index: inner_index,
                        } => {
                            object_handle = inner_object;
                            key_index += 1 + inner_index;
                            continue;
                        }
                    }
                }
            }
            if key_index + 1 == path_key_items.len() {
                if let PathKey::Key(key_value) = &path_key_items[key_index]
                    && let Some(native_payload) = object_handle.get_native_payload()
                    && self
                        .get_object_class(&object_handle)
                        .method_map
                        .get(&b"offsetunset"[..])
                        .is_some_and(|unset_method| unset_method.is_internal_method())
                    && let Some(remove_result) =
                        native_payload.remove_element(&key_value.resolve_reference())
                {
                    return remove_result.map_err(|element_error| {
                        ThrownError::create_error(
                            element_error.class_name,
                            element_error.error_message,
                        )
                        .into()
                    });
                }
                self.call_array_access_method(
                    Some(&mut *current_frame),
                    &object_handle,
                    b"offsetunset",
                    vec![key_argument],
                    line_number,
                )?;
                return Ok(());
            }
            let mut element_value = self.call_array_access_method(
                Some(&mut *current_frame),
                &object_handle,
                b"offsetget",
                vec![key_argument],
                line_number,
            )?;
            if let PhpValue::Object(inner_object) = element_value {
                object_handle = inner_object;
                key_index += 1;
                continue;
            }
            self.note_indirect_modification(&object_handle, &element_value);
            match unset_path(
                &mut element_value,
                &path_key_items[key_index + 1..],
                &mut self.diagnostic_items,
            )? {
                PathOutcome::Done(()) => return Ok(()),
                PathOutcome::ObjectReached {
                    object_handle: inner_object,
                    key_index: inner_index,
                } => {
                    object_handle = inner_object;
                    key_index += 1 + inner_index;
                }
            }
        }
    }

    /// `count($o)` for a `Countable` object: its `count()` as an int;
    /// `None` for any other object.
    pub(super) fn count_countable_object(
        &mut self,
        running_frame: Option<&mut CallFrame>,
        object_handle: &ObjectHandle,
        call_line: u32,
    ) -> Result<Option<i64>, RaisedError> {
        let object_class = self.get_object_class(object_handle);
        if !object_class.ancestor_name_set.contains(&b"countable"[..]) {
            return Ok(None);
        }
        let Some(runtime_method) = object_class.method_map.get(&b"count"[..]).cloned() else {
            return Ok(None);
        };
        let pending_call = self.make_method_call(
            &runtime_method,
            Some(object_handle.clone()),
            object_class,
            Vec::new(),
        );
        let count_value = self.run_nested_call(running_frame, pending_call, call_line)?;
        Ok(Some(convert_to_int(
            &count_value.resolve_reference(),
            &mut self.diagnostic_items,
        )))
    }

    /// Every key and value of a `Traversable` (its `IteratorAggregate`
    /// followed to an `Iterator`), in order, as `[...$o]` reads them;
    /// `visit_entry` gets each one as it comes.
    pub(super) fn walk_traversable(
        &mut self,
        current_frame: &mut CallFrame,
        object_handle: ObjectHandle,
        line_number: u32,
        visit_entry: &mut EntryVisitor<'_, 'run>,
    ) -> Result<(), RaisedError> {
        let iterator_object =
            self.resolve_iterator_object(Some(&mut *current_frame), object_handle, line_number)?;
        Self::check_generator_open(&iterator_object)?;
        self.call_iterator_method(
            Some(&mut *current_frame),
            &iterator_object,
            b"rewind",
            line_number,
        )?;
        loop {
            let valid_value = self.call_iterator_method(
                Some(&mut *current_frame),
                &iterator_object,
                b"valid",
                line_number,
            )?;
            if !convert_to_bool(&valid_value.resolve_reference(), &mut self.diagnostic_items) {
                return Ok(());
            }
            let element_value = self
                .call_iterator_method(
                    Some(&mut *current_frame),
                    &iterator_object,
                    b"current",
                    line_number,
                )?
                .resolve_reference();
            let key_value = self
                .call_iterator_method(
                    Some(&mut *current_frame),
                    &iterator_object,
                    b"key",
                    line_number,
                )?
                .resolve_reference();
            visit_entry(self, current_frame, key_value, element_value)?;
            self.call_iterator_method(
                Some(&mut *current_frame),
                &iterator_object,
                b"next",
                line_number,
            )?;
        }
    }

    /// The data of an internal class that keeps its elements itself
    /// ([`nphp_runtime::php_object::ObjectPayload::update_element`]), when
    /// the object's class keeps the built-in `offsetGet()` and
    /// `offsetSet()`; a user override goes through the methods.
    fn find_element_store(
        &self,
        object_handle: &ObjectHandle,
    ) -> Option<std::rc::Rc<dyn nphp_runtime::php_object::ObjectPayload>> {
        let native_payload = object_handle.get_native_payload()?;
        let object_class = self.get_object_class(object_handle);
        for method_name in [&b"offsetget"[..], &b"offsetset"[..]] {
            if !object_class
                .method_map
                .get(method_name)?
                .is_internal_method()
            {
                return None;
            }
        }
        Some(native_payload)
    }

    /// Whether the object's class keeps the built-in versions of these
    /// methods (lowercase names).
    fn has_internal_methods(
        &self,
        object_handle: &ObjectHandle,
        method_name_items: &[&[u8]],
    ) -> bool {
        let object_class = self.get_object_class(object_handle);
        method_name_items.iter().all(|method_name| {
            object_class
                .method_map
                .get(*method_name)
                .is_some_and(|runtime_method| runtime_method.is_internal_method())
        })
    }

    /// Whether a value can be iterated with `foreach` as an object: a
    /// generator or any `Traversable`.
    pub(super) fn is_traversable_object(&self, object_handle: &ObjectHandle) -> bool {
        Self::is_generator_object(object_handle)
            || self
                .get_object_class(object_handle)
                .ancestor_name_set
                .contains(&b"traversable"[..])
    }

    /// PHP's notice for a change made to what `offsetGet()` returned,
    /// which never reaches the object (unless it is an object itself, or
    /// `offsetGet()` returned a reference).
    pub(super) fn note_indirect_modification(
        &mut self,
        object_handle: &ObjectHandle,
        element_value: &PhpValue,
    ) {
        if matches!(element_value, PhpValue::Object(_) | PhpValue::Reference(_)) {
            return;
        }
        self.diagnostic_items
            .push(RuntimeDiagnostic::create_notice(format!(
                "Indirect modification of overloaded element of {} has no effect",
                object_handle.get_display_class_name()
            )));
    }
}

/// Runs a path action on a lone value (what `offsetGet()` returned, or the
/// new value for `offsetSet()`).
fn run_element_action<R>(
    element_value: &mut PhpValue,
    element_action: &mut ElementAction<'_, R>,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<R, ThrownError> {
    element_action(
        PathElement::Value {
            element_value,
            was_missing: false,
            missing_key: None,
        },
        diagnostic_items,
    )
}
