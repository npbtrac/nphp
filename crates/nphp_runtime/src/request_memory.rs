//! Releasing everything a request allocated.
//!
//! Memory is reference counted, so a cycle (`$a->self = $a`,
//! `$x[0] = &$x`) is never freed on its own. Every cycle goes through an
//! object's property table or a reference cell (arrays are values, so an
//! array can't contain itself without a reference). The object store
//! already knows every live object (see [`crate::php_object`]); this
//! module also keeps a weak list of every reference cell. At the end of a
//! request, [`release_request_memory`] empties all of them, which breaks
//! every cycle.

use std::cell::RefCell;
use std::rc::Weak;

use crate::php_object::{self, ObjectHandle};
use crate::php_reference::PhpReference;
use crate::php_value::PhpValue;

/// Records a reference cell, so cycles through it can be broken when the
/// request ends.
pub(crate) fn register_reference(php_reference: &PhpReference) {
    let weak_cell = php_reference.downgrade_cell();
    let _ = REFERENCE_REGISTRY.try_with(|reference_registry| {
        if let Ok(mut registry_guard) = reference_registry.try_borrow_mut() {
            registry_guard.push_cell(weak_cell);
        }
    });
}

/// Every object still alive, by increasing object id: at the end of a
/// request PHP calls their destructors in this order before freeing
/// memory (`zend_objects_store_call_destructors` walks the store by id;
/// as ids are reused, this is not always the creation order). Skip the
/// objects whose destructor already ran (see
/// [`ObjectHandle::has_pending_destructor`]).
pub fn collect_live_object_items() -> Vec<ObjectHandle> {
    php_object::collect_store_object_items()
}

/// Frees what is left at the end of a request, including values kept
/// alive only by reference cycles (`$a->self = $a`, `$x[0] = &$x`).
/// Destructors are not run: call [`collect_live_object_items`] first.
///
/// Every live object loses its properties and is marked as destructed,
/// every live reference cell is set to null, and the pending destructor
/// queue is emptied. Values the engine still holds stay valid (as empty
/// objects and null references). When no object is left, object ids
/// start again at 1.
pub fn release_request_memory() {
    let mut released_value_items = Vec::new();
    let live_object_items = collect_live_object_items();
    for live_object in &live_object_items {
        live_object.mark_destructed();
        released_value_items.extend(live_object.take_owned_content());
    }
    for weak_cell in take_registered_cell_items() {
        let Some(value_cell) = weak_cell.upgrade() else {
            continue;
        };
        if let Ok(mut value_guard) = value_cell.try_borrow_mut() {
            released_value_items.push(std::mem::take(&mut *value_guard));
        }
    }
    for released_value in released_value_items {
        php_object::release_value_deferred(released_value);
    }
    drop(live_object_items);
    loop {
        let pending_items = php_object::take_pending_destructor_items();
        if pending_items.is_empty() {
            break;
        }
        for pending_object in pending_items {
            php_object::release_value_deferred(PhpValue::Object(pending_object));
        }
    }
    php_object::reset_empty_object_store();
}

#[cfg(test)]
/// The number of reference cells the registry tracks (live or not yet
/// pruned).
pub(crate) fn get_registered_cell_count() -> usize {
    REFERENCE_REGISTRY
        .try_with(|reference_registry| reference_registry.borrow().cell_items.len())
        .unwrap_or(0)
}

thread_local! {
    static REFERENCE_REGISTRY: RefCell<ReferenceRegistry> = const {
        RefCell::new(ReferenceRegistry {
            cell_items: Vec::new(),
            prune_threshold: ReferenceRegistry::MIN_PRUNE_THRESHOLD,
        })
    };
}

struct ReferenceRegistry {
    cell_items: Vec<Weak<RefCell<PhpValue>>>,
    /// When the list reaches this length, dead cells are dropped from it.
    prune_threshold: usize,
}

impl ReferenceRegistry {
    const MIN_PRUNE_THRESHOLD: usize = 64;

    fn push_cell(&mut self, weak_cell: Weak<RefCell<PhpValue>>) {
        self.cell_items.push(weak_cell);
        if self.cell_items.len() >= self.prune_threshold {
            self.cell_items
                .retain(|registered_cell| registered_cell.strong_count() > 0);
            // Prune again only once the live cells have doubled, so the
            // cost per registration stays constant.
            self.prune_threshold = (self.cell_items.len() * 2).max(Self::MIN_PRUNE_THRESHOLD);
        }
    }
}

/// The live cells of the registry (dead ones are pruned; live ones stay
/// registered, as the engine may still hold them).
fn take_registered_cell_items() -> Vec<Weak<RefCell<PhpValue>>> {
    REFERENCE_REGISTRY
        .try_with(|reference_registry| {
            let mut registry_guard = reference_registry.borrow_mut();
            registry_guard
                .cell_items
                .retain(|registered_cell| registered_cell.strong_count() > 0);
            let kept_cell_items = registry_guard.cell_items.clone();
            registry_guard.prune_threshold =
                (kept_cell_items.len() * 2).max(ReferenceRegistry::MIN_PRUNE_THRESHOLD);
            kept_cell_items
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::php_array::{ArrayKey, PhpArray};
    use crate::php_object::get_live_object_count;
    use crate::php_string::PhpString;

    fn reset_request_state() {
        release_request_memory();
        assert_eq!(get_live_object_count(), 0);
    }

    #[test]
    fn test_reference_cycle_through_object_released() {
        reset_request_state();
        let cycle_object = ObjectHandle::create_object(PhpString::from("stdClass"), false);
        let cycle_reference =
            PhpReference::create_reference(PhpValue::Object(cycle_object.clone()));
        let weak_cell = cycle_reference.downgrade_cell();
        cycle_object.set_attached_value(PhpValue::Reference(cycle_reference));
        drop(cycle_object);
        assert_eq!(get_live_object_count(), 1);
        assert!(weak_cell.upgrade().is_some());
        release_request_memory();
        assert_eq!(get_live_object_count(), 0);
        assert!(weak_cell.upgrade().is_none());
    }

    #[test]
    fn test_self_cycle_with_destructor_released() {
        reset_request_state();
        let cycle_object = ObjectHandle::create_object(PhpString::from("Demo"), true);
        cycle_object.set_attached_value(PhpValue::Object(cycle_object.clone()));
        drop(cycle_object);
        let live_object_items = collect_live_object_items();
        assert_eq!(live_object_items.len(), 1);
        assert!(live_object_items[0].has_pending_destructor());
        drop(live_object_items);
        release_request_memory();
        assert_eq!(get_live_object_count(), 0);
        assert!(php_object::take_pending_destructor_items().is_empty());
    }

    #[test]
    fn test_ids_restart_after_release() {
        reset_request_state();
        let first_object = ObjectHandle::create_object(PhpString::from("stdClass"), false);
        let second_object = ObjectHandle::create_object(PhpString::from("stdClass"), false);
        drop(first_object);
        drop(second_object);
        release_request_memory();
        let new_object = ObjectHandle::create_object(PhpString::from("stdClass"), false);
        assert_eq!(new_object.get_object_id(), 1);
    }

    #[test]
    fn test_held_object_survives_release() {
        reset_request_state();
        let held_object = ObjectHandle::create_object(PhpString::from("Demo"), true);
        release_request_memory();
        assert_eq!(get_live_object_count(), 1);
        assert!(!held_object.has_pending_destructor());
        drop(held_object);
        assert!(php_object::take_pending_destructor_items().is_empty());
        assert_eq!(get_live_object_count(), 0);
    }

    #[test]
    fn test_registry_pruned() {
        reset_request_state();
        for _ in 0..10_000 {
            let _ = PhpReference::create_reference(PhpValue::Int(1));
        }
        assert!(get_registered_cell_count() < ReferenceRegistry::MIN_PRUNE_THRESHOLD);
        let kept_reference_items: Vec<PhpReference> = (0..1_000)
            .map(|_| PhpReference::create_reference(PhpValue::Int(1)))
            .collect();
        for _ in 0..10_000 {
            let _ = PhpReference::create_reference(PhpValue::Int(1));
        }
        assert!(get_registered_cell_count() <= 2 * kept_reference_items.len() + 1);
        release_request_memory();
        assert!(
            kept_reference_items
                .iter()
                .all(|kept_reference| matches!(kept_reference.get_value(), PhpValue::Null))
        );
    }

    #[test]
    #[ignore = "needs PhpArray"]
    fn test_property_self_cycle_released() {
        reset_request_state();
        let cycle_object = ObjectHandle::create_object(PhpString::from("stdClass"), false);
        cycle_object.write_property(
            PhpString::from("self"),
            PhpValue::Object(cycle_object.clone()),
        );
        drop(cycle_object);
        assert_eq!(get_live_object_count(), 1);
        release_request_memory();
        assert_eq!(get_live_object_count(), 0);
    }

    #[test]
    #[ignore = "needs PhpArray"]
    fn test_array_reference_cycle_released() {
        // $x = []; $x[0] = &$x;
        reset_request_state();
        let array_reference =
            PhpReference::create_reference(PhpValue::Array(PhpArray::create_empty()));
        let weak_cell = array_reference.downgrade_cell();
        array_reference.update_value(|current_value| {
            if let PhpValue::Array(current_array) = current_value {
                current_array.set_value(
                    ArrayKey::Int(0),
                    PhpValue::Reference(array_reference.clone()),
                );
            }
        });
        drop(array_reference);
        assert!(weak_cell.upgrade().is_some());
        release_request_memory();
        assert!(weak_cell.upgrade().is_none());
    }
}
