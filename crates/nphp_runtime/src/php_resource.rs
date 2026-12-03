//! PHP resources: handles to things that aren't PHP values, such as an
//! open file (a stream), a stream context or a directory.
//!
//! As in php-src's resource list (`EG(regular_list)`):
//!
//! - ids start at 1 and are never reused within a request, so the fifth
//!   resource is `Resource id #5` even when the first four are gone;
//! - closing a resource (`fclose()`) frees what it holds, but the value
//!   stays: it becomes `resource(5) of type (Unknown)`, and `gettype()`
//!   says "resource (closed)";
//! - the resource is freed when the last value that holds it goes away,
//!   which closes a file that was never closed.
//!
//! What a resource holds is Rust data ([`ResourceHandle::get_payload`]),
//! owned by the extension that made it.

use std::any::Any;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};

/// A handle to a resource. `$b = $a` clones the handle: both see the same
/// resource.
#[derive(Clone)]
pub struct ResourceHandle {
    resource_storage: Rc<ResourceStorage>,
}

impl ResourceHandle {
    /// The type name of a closed resource.
    pub const CLOSED_TYPE_NAME: &'static str = "Unknown";

    /// Creates a resource of type `type_name` ("stream",
    /// "stream-context", ...) holding `native_payload`, with the next id.
    pub fn create_resource(type_name: &'static str, native_payload: Rc<dyn Any>) -> Self {
        RESOURCE_STORE.with(|resource_store| {
            let mut store_guard = resource_store.borrow_mut();
            store_guard.last_resource_id += 1;
            let resource_id = store_guard.last_resource_id;
            let resource_storage = Rc::new(ResourceStorage {
                resource_id,
                resource_state: RefCell::new(ResourceState {
                    type_name,
                    native_payload: Some(native_payload),
                }),
            });
            store_guard
                .live_resource_map
                .insert(resource_id, Rc::downgrade(&resource_storage));
            ResourceHandle { resource_storage }
        })
    }

    /// The id: `(int) $resource`, the `5` in `Resource id #5`.
    pub fn get_resource_id(&self) -> i64 {
        self.resource_storage.resource_id
    }

    /// The type name `get_resource_type()` returns: "Unknown" once
    /// closed.
    pub fn get_type_name(&self) -> &'static str {
        self.resource_storage.resource_state.borrow().type_name
    }

    pub fn is_closed(&self) -> bool {
        self.resource_storage
            .resource_state
            .borrow()
            .native_payload
            .is_none()
    }

    /// What the resource holds, when it is open and holds a `PayloadType`.
    pub fn get_payload<PayloadType: Any>(&self) -> Option<Rc<PayloadType>> {
        let native_payload = self
            .resource_storage
            .resource_state
            .borrow()
            .native_payload
            .clone()?;
        native_payload.downcast::<PayloadType>().ok()
    }

    /// Closes the resource: it no longer holds anything and its type
    /// becomes "Unknown". Returns what it held (nothing when it was
    /// already closed), for the caller to finish with.
    pub fn close_resource(&self) -> Option<Rc<dyn Any>> {
        let mut state_guard = self.resource_storage.resource_state.borrow_mut();
        state_guard.type_name = Self::CLOSED_TYPE_NAME;
        state_guard.native_payload.take()
    }

    /// Whether both handles are the same resource (`===`).
    pub fn is_same_resource(&self, other_resource: &ResourceHandle) -> bool {
        Rc::ptr_eq(&self.resource_storage, &other_resource.resource_storage)
    }

    /// The number of values holding the resource.
    pub fn get_handle_count(&self) -> usize {
        Rc::strong_count(&self.resource_storage)
    }

    /// A handle that doesn't keep the resource alive (what a stream keeps
    /// of its own resource).
    pub fn downgrade_handle(&self) -> WeakResourceHandle {
        WeakResourceHandle {
            resource_storage: Rc::downgrade(&self.resource_storage),
        }
    }
}

/// A handle to a resource that doesn't keep it alive.
#[derive(Clone, Default)]
pub struct WeakResourceHandle {
    resource_storage: Weak<ResourceStorage>,
}

impl WeakResourceHandle {
    /// The resource, while something still holds it.
    pub fn upgrade_handle(&self) -> Option<ResourceHandle> {
        self.resource_storage
            .upgrade()
            .map(|resource_storage| ResourceHandle { resource_storage })
    }
}

impl std::fmt::Debug for ResourceHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "Resource({}, {})",
            self.get_resource_id(),
            self.get_type_name()
        )
    }
}

/// Every live resource, by id (`get_resources()`).
pub fn collect_live_resource_items() -> Vec<ResourceHandle> {
    RESOURCE_STORE
        .try_with(|resource_store| {
            resource_store
                .borrow()
                .live_resource_map
                .values()
                .filter_map(Weak::upgrade)
                .map(|resource_storage| ResourceHandle { resource_storage })
                .collect()
        })
        .unwrap_or_default()
}

/// Starts the ids at 1 again when no resource is alive, so each request
/// numbers its resources from 1 as PHP does. Returns whether it did.
pub fn reset_empty_resource_store() -> bool {
    RESOURCE_STORE
        .try_with(|resource_store| {
            let Ok(mut store_guard) = resource_store.try_borrow_mut() else {
                return false;
            };
            if !store_guard.live_resource_map.is_empty() {
                return false;
            }
            store_guard.last_resource_id = 0;
            true
        })
        .unwrap_or(false)
}

struct ResourceStorage {
    resource_id: i64,
    resource_state: RefCell<ResourceState>,
}

impl Drop for ResourceStorage {
    fn drop(&mut self) {
        let _ = RESOURCE_STORE.try_with(|resource_store| {
            if let Ok(mut store_guard) = resource_store.try_borrow_mut() {
                store_guard.live_resource_map.remove(&self.resource_id);
            }
        });
    }
}

struct ResourceState {
    type_name: &'static str,
    native_payload: Option<Rc<dyn Any>>,
}

#[derive(Default)]
struct ResourceStore {
    last_resource_id: i64,
    live_resource_map: BTreeMap<i64, Weak<ResourceStorage>>,
}

thread_local! {
    static RESOURCE_STORE: RefCell<ResourceStore> = RefCell::new(ResourceStore::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ids_never_reused_and_closed_keeps_value() {
        assert!(reset_empty_resource_store());
        let first_resource = ResourceHandle::create_resource("stream", Rc::new(7_u32));
        let second_resource = ResourceHandle::create_resource("stream", Rc::new(8_u32));
        assert_eq!(first_resource.get_resource_id(), 1);
        drop(second_resource);
        let third_resource = ResourceHandle::create_resource("stream-context", Rc::new(()));
        assert_eq!(third_resource.get_resource_id(), 3);
        assert_eq!(collect_live_resource_items().len(), 2);
        assert_eq!(first_resource.get_payload::<u32>().as_deref(), Some(&7));
        assert!(first_resource.get_payload::<i64>().is_none());
        assert!(first_resource.close_resource().is_some());
        assert!(first_resource.is_closed());
        assert_eq!(first_resource.get_type_name(), "Unknown");
        assert!(first_resource.close_resource().is_none());
        assert!(!reset_empty_resource_store());
        drop(first_resource);
        drop(third_resource);
        assert!(reset_empty_resource_store());
    }
}
