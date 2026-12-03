//! Lazy objects (PHP 8.4): ghosts, whose initializer fills the object
//! itself when it is first used, and proxies, whose factory returns the
//! instance they then forward to (php-src's `zend_lazy_objects.c`).
//!
//! A lazy object's properties are "lazy" until it is initialized: they
//! are uninitialized in its property table (`var_dump` shows the typed
//! ones as `uninitialized(int)`). The keys of the ones still lazy
//! are kept in its [`LazyState`]; `skipLazyInitialization()` and
//! `setRawValueWithoutLazyInitialization()` take keys out, and an object
//! with none left is a plain object.

use std::rc::Rc;

use nphp_runtime::{LazyKind, LazyState, ObjectHandle, PhpArray, PhpString, PhpValue};

use super::class_registry::RuntimeClass;
use super::object_operation::describe_value_type;
use super::{CallFrame, RaisedError, ScriptRunner};
use crate::value_operation::ThrownError;

/// `ReflectionClass::SKIP_DESTRUCTOR`.
pub(super) const SKIP_DESTRUCTOR_OPTION: i64 = 16;

impl ScriptRunner<'_> {
    /// php-src's `zend_object_make_lazy()`: a new lazy instance of a class
    /// (`existing_object` is `None`), or an existing object reset to a
    /// lazy one (`resetAsLazyGhost()`, `resetAsLazyProxy()`).
    pub(super) fn make_object_lazy(
        &mut self,
        current_frame: Option<&mut CallFrame>,
        runtime_class: &Rc<RuntimeClass>,
        existing_object: Option<&ObjectHandle>,
        lazy_kind: LazyKind,
        initializer_value: PhpValue,
        option_bits: i64,
    ) -> Result<ObjectHandle, RaisedError> {
        self.check_lazy_class(runtime_class)?;
        let object_handle = match existing_object {
            None => {
                Self::check_instantiable(runtime_class)?;
                if let Some(current_frame) = current_frame {
                    let call_line = current_frame.call_line;
                    self.ensure_class_initialized(current_frame, runtime_class, call_line)?;
                }
                let object_handle = ObjectHandle::create_object(
                    runtime_class.class_name.clone(),
                    runtime_class.magic_method_set.destructor_method.is_some(),
                );
                self.attach_native_payload(runtime_class, &object_handle);
                object_handle
            }
            Some(existing_object) => {
                match existing_object.get_lazy_state() {
                    // An initialized proxy is reset: it forgets its instance.
                    Some(LazyState::InitializedProxy(_)) => {
                        existing_object.set_lazy_state(None);
                    }
                    Some(LazyState::Uninitialized { .. }) => {}
                    None => {
                        if option_bits & SKIP_DESTRUCTOR_OPTION == 0
                            && existing_object.has_pending_destructor()
                        {
                            self.call_destructor(existing_object)?;
                        }
                    }
                }
                existing_object.clone()
            }
        };
        // Only the declared properties stay: dynamic ones go, and each
        // declared one becomes lazy (a readonly one already set on a final
        // class or property is kept, as php-src keeps it).
        let object_class = self.get_object_class(&object_handle);
        let mut lazy_key_items = Vec::new();
        let mut kept_table = PhpArray::create_empty();
        let old_table = object_handle.get_property_table();
        for runtime_property in collect_instance_properties(&object_class) {
            let table_key = runtime_property.table_key.clone();
            let old_value = old_table
                .get_value(&nphp_runtime::ArrayKey::String(table_key.clone()))
                .cloned();
            if let Some(old_value) = &old_value
                && runtime_property.is_readonly
                && !matches!(old_value, PhpValue::Uninitialized)
                && (object_class.is_final || runtime_property.is_final)
            {
                kept_table.set_value(nphp_runtime::ArrayKey::String(table_key), old_value.clone());
                continue;
            }
            kept_table.set_value(
                nphp_runtime::ArrayKey::String(table_key.clone()),
                PhpValue::Uninitialized,
            );
            lazy_key_items.push(table_key);
        }
        // The old values are dropped after the table is replaced.
        let replaced_table = object_handle
            .update_property_table(|property_table| std::mem::replace(property_table, kept_table));
        drop(replaced_table);
        // An object with no properties is never lazy.
        if lazy_key_items.is_empty() {
            return Ok(object_handle);
        }
        object_handle.set_lazy_state(Some(LazyState::Uninitialized {
            lazy_kind,
            initializer_value,
            option_bits,
            lazy_key_items,
        }));
        Ok(object_handle)
    }

    /// php-src's `zend_lazy_object_init()`: initializes a lazy object (once)
    /// and returns the object its properties live in: itself for a ghost,
    /// the instance for a proxy.
    pub(super) fn initialize_lazy_object(
        &mut self,
        current_frame: Option<&mut CallFrame>,
        object_handle: &ObjectHandle,
    ) -> Result<ObjectHandle, RaisedError> {
        let Some(lazy_state) = object_handle.get_lazy_state() else {
            return Ok(object_handle.clone());
        };
        let (lazy_kind, initializer_value, lazy_key_items) = match lazy_state {
            LazyState::InitializedProxy(instance_object) => {
                return self.initialize_lazy_object(current_frame, &instance_object);
            }
            LazyState::Uninitialized {
                lazy_kind,
                ref initializer_value,
                ref lazy_key_items,
                ..
            } => (lazy_kind, initializer_value.clone(), lazy_key_items.clone()),
        };
        let call_line = self.find_current_line();
        // While the initializer runs, the object is not lazy (php-src
        // prevents reentrant initialization the same way).
        object_handle.set_lazy_state(None);
        if lazy_kind == LazyKind::LazyProxy {
            let factory_result = self.call_callable_value(
                current_frame,
                &initializer_value,
                vec![PhpValue::Object(object_handle.clone())],
                call_line,
            );
            let instance_object = match factory_result
                .and_then(|returned_value| self.check_proxy_instance(object_handle, returned_value))
            {
                Ok(instance_object) => instance_object,
                Err(raised_error) => {
                    object_handle.set_lazy_state(Some(lazy_state));
                    return Err(raised_error);
                }
            };
            // From now on every access goes to the instance.
            let replaced_table = object_handle.update_property_table(|property_table| {
                std::mem::replace(property_table, PhpArray::create_empty())
            });
            drop(replaced_table);
            object_handle
                .set_lazy_state(Some(LazyState::InitializedProxy(instance_object.clone())));
            return Ok(instance_object);
        }
        // A ghost: its lazy properties get their defaults, then the
        // initializer runs; if it fails, the object is lazy again, as it
        // was.
        let table_snapshot = object_handle.get_property_table();
        self.fill_lazy_defaults(object_handle, &lazy_key_items);
        let initializer_result = self.call_callable_value(
            current_frame,
            &initializer_value,
            vec![PhpValue::Object(object_handle.clone())],
            call_line,
        );
        let failed_error = match initializer_result {
            Ok(PhpValue::Null) => None,
            Ok(_) => Some(RaisedError::from(ThrownError::create_error(
                "TypeError",
                "Lazy object initializer must return NULL or no value",
            ))),
            Err(raised_error) => Some(raised_error),
        };
        if let Some(raised_error) = failed_error {
            let replaced_table = object_handle.update_property_table(|property_table| {
                std::mem::replace(property_table, table_snapshot)
            });
            drop(replaced_table);
            object_handle.set_lazy_state(Some(lazy_state));
            return Err(raised_error);
        }
        Ok(object_handle.clone())
    }

    /// A value with a lazy object in it initialized (the object its
    /// properties live in); any other value as it is.
    pub(super) fn initialize_lazy_value(
        &mut self,
        current_frame: &mut CallFrame,
        php_value: PhpValue,
    ) -> Result<PhpValue, RaisedError> {
        match php_value {
            PhpValue::Object(object_handle) if object_handle.is_lazy() => Ok(PhpValue::Object(
                self.initialize_lazy_object(Some(current_frame), &object_handle)?,
            )),
            other_value => Ok(other_value),
        }
    }

    /// php-src's `zend_lazy_object_mark_as_initialized()`: the lazy
    /// properties get their defaults; the initializer doesn't run.
    pub(super) fn mark_lazy_initialized(&mut self, object_handle: &ObjectHandle) -> ObjectHandle {
        match object_handle.get_lazy_state() {
            Some(LazyState::Uninitialized { lazy_key_items, .. }) => {
                self.fill_lazy_defaults(object_handle, &lazy_key_items);
                object_handle.set_lazy_state(None);
                object_handle.clone()
            }
            Some(LazyState::InitializedProxy(instance_object)) => instance_object,
            None => object_handle.clone(),
        }
    }

    /// The object a property access works on, before the property is
    /// looked up: an initialized proxy's instance; for a lazy property of
    /// an uninitialized object (by table key), the object once
    /// initialized. `None` when the access stays on `object_handle`.
    pub(super) fn redirect_lazy_access(
        &mut self,
        current_frame: &mut CallFrame,
        object_handle: &ObjectHandle,
        table_key: Option<&PhpString>,
    ) -> Result<Option<ObjectHandle>, RaisedError> {
        match object_handle.get_lazy_state() {
            None => Ok(None),
            Some(LazyState::InitializedProxy(instance_object)) => Ok(Some(instance_object)),
            Some(LazyState::Uninitialized { lazy_key_items, .. }) => {
                if table_key.is_some_and(|table_key| lazy_key_items.contains(table_key)) {
                    self.initialize_lazy_object(Some(current_frame), object_handle)
                        .map(Some)
                } else {
                    Ok(None)
                }
            }
        }
    }

    /// For an access to a property the object doesn't have (dynamic or
    /// undefined): an uninitialized lazy object is initialized first.
    /// `None` when the object isn't lazy.
    pub(super) fn redirect_missing_access(
        &mut self,
        current_frame: &mut CallFrame,
        object_handle: &ObjectHandle,
    ) -> Result<Option<ObjectHandle>, RaisedError> {
        if !object_handle.is_lazy() {
            return Ok(None);
        }
        self.initialize_lazy_object(Some(current_frame), object_handle)
            .map(Some)
    }

    /// Sets a lazy property's value without initializing the object
    /// (`skipLazyInitialization()` with its default,
    /// `setRawValueWithoutLazyInitialization()`); an object with no lazy
    /// property left is no longer lazy.
    pub(super) fn settle_lazy_property(
        &mut self,
        object_handle: &ObjectHandle,
        table_key: &PhpString,
        settled_value: PhpValue,
    ) {
        object_handle.write_property(table_key.clone(), settled_value);
        object_handle.remove_lazy_key(table_key);
        if let Some(LazyState::Uninitialized { lazy_key_items, .. }) =
            object_handle.get_lazy_state()
            && lazy_key_items.is_empty()
        {
            object_handle.set_lazy_state(None);
        }
    }

    /// The property a `ReflectionProperty` of `class_name` means on an
    /// object: the object's class's (a subclass may redeclare it), else
    /// the reflected class's.
    pub(super) fn find_object_property(
        &self,
        object_handle: &ObjectHandle,
        class_name: &[u8],
        property_name: &[u8],
    ) -> Option<Rc<super::class_registry::RuntimeProperty>> {
        let object_class = self.get_object_class(object_handle);
        if let Some(runtime_property) = object_class.property_map.get(property_name) {
            return Some(runtime_property.clone());
        }
        self.find_class(class_name)?
            .property_map
            .get(property_name)
            .cloned()
    }

    /// The object a property of a lazy proxy lives in: past initialized
    /// proxies, to the instance.
    pub(super) fn find_proxy_target(object_handle: &ObjectHandle) -> ObjectHandle {
        let mut target_object = object_handle.clone();
        while let Some(LazyState::InitializedProxy(instance_object)) =
            target_object.get_lazy_state()
        {
            target_object = instance_object;
        }
        target_object
    }

    /// Makes a property (by table key) lazy again, after a failed
    /// `setRawValueWithoutLazyInitialization()`.
    pub(super) fn restore_lazy_key(object_handle: &ObjectHandle, table_key: &PhpString) {
        object_handle.update_lazy_keys(|lazy_key_items| {
            if !lazy_key_items.contains(table_key) {
                lazy_key_items.push(table_key.clone());
            }
        });
    }

    /// "Cannot make instance of internal class lazy: A is internal".
    fn check_lazy_class(&self, runtime_class: &Rc<RuntimeClass>) -> Result<(), RaisedError> {
        let make_error = |error_message: String| -> RaisedError {
            ThrownError::create_error("Error", error_message).into()
        };
        if self.is_internal_class(runtime_class) && runtime_class.lower_name != b"stdclass" {
            return Err(make_error(format!(
                "Cannot make instance of internal class lazy: {} is internal",
                runtime_class.get_name_text()
            )));
        }
        let mut parent_class = runtime_class.parent_class.clone();
        while let Some(ancestor_class) = parent_class {
            if self.is_internal_class(&ancestor_class) && ancestor_class.lower_name != b"stdclass" {
                return Err(make_error(format!(
                    "Cannot make instance of internal class lazy: {} inherits internal class {}",
                    runtime_class.get_name_text(),
                    ancestor_class.get_name_text()
                )));
            }
            parent_class = ancestor_class.parent_class.clone();
        }
        Ok(())
    }

    /// php-src's `zend_lazy_object_compatible()`: a proxy's instance is of
    /// its class, or of a parent with the same properties, destructor and
    /// `__clone()`.
    fn check_proxy_instance(
        &self,
        proxy_object: &ObjectHandle,
        returned_value: PhpValue,
    ) -> Result<ObjectHandle, RaisedError> {
        let proxy_class = self.get_object_class(proxy_object);
        let PhpValue::Object(instance_object) = returned_value else {
            return Err(ThrownError::create_error(
                "TypeError",
                format!(
                    "Lazy proxy factory must return an instance of a class compatible with {}, {} returned",
                    proxy_class.get_name_text(),
                    describe_value_type(&returned_value)
                ),
            )
            .into());
        };
        let instance_class = self.get_object_class(&instance_object);
        let is_compatible = Rc::ptr_eq(&instance_class, &proxy_class)
            || (proxy_class
                .ancestor_name_set
                .contains(instance_class.lower_name.as_slice())
                && collect_instance_properties(&proxy_class).len()
                    == collect_instance_properties(&instance_class).len()
                && is_same_method(
                    &proxy_class.magic_method_set.destructor_method,
                    &instance_class.magic_method_set.destructor_method,
                )
                && is_same_method(
                    &proxy_class.magic_method_set.clone_method,
                    &instance_class.magic_method_set.clone_method,
                ));
        if !is_compatible {
            return Err(ThrownError::create_error(
                "TypeError",
                format!(
                    "The real instance class {} is not compatible with the proxy class {}. The proxy must be a instance of the same class as the real instance, or a sub-class with no additional properties, and no overrides of the __destructor or __clone methods.",
                    instance_class.get_name_text(),
                    proxy_class.get_name_text()
                ),
            )
            .into());
        }
        if instance_object.is_same_object(proxy_object) || instance_object.is_lazy() {
            return Err(ThrownError::create_error(
                "Error",
                "Lazy proxy factory must return a non-lazy object",
            )
            .into());
        }
        Ok(instance_object)
    }

    /// Gives each lazy property (by table key) its default value.
    fn fill_lazy_defaults(&self, object_handle: &ObjectHandle, lazy_key_items: &[PhpString]) {
        let object_class = self.get_object_class(object_handle);
        let default_table = object_class
            .default_table
            .borrow()
            .clone()
            .unwrap_or_default();
        for table_key in lazy_key_items {
            match default_table
                .get_value(&nphp_runtime::ArrayKey::String(table_key.clone()))
                .cloned()
            {
                Some(default_value) => {
                    object_handle.write_property(table_key.clone(), default_value)
                }
                // A property a new object doesn't have in its table (typed,
                // with no default) isn't kept either.
                None => drop(object_handle.remove_property(table_key)),
            }
        }
    }
}

/// A class's instance properties with storage (a virtual hooked property
/// has none), in table order.
fn collect_instance_properties(
    runtime_class: &RuntimeClass,
) -> Vec<Rc<super::class_registry::RuntimeProperty>> {
    runtime_class
        .layout_items
        .iter()
        .filter(|runtime_property| !runtime_property.is_virtual)
        .cloned()
        .collect()
}

fn is_same_method(
    first_method: &Option<Rc<super::class_registry::RuntimeMethod>>,
    second_method: &Option<Rc<super::class_registry::RuntimeMethod>>,
) -> bool {
    match (first_method, second_method) {
        (Some(first_method), Some(second_method)) => {
            Rc::ptr_eq(first_method, second_method)
                || first_method.declaring_class_id == second_method.declaring_class_id
        }
        (None, None) => true,
        _ => false,
    }
}
