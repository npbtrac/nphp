//! Releasing everything a request allocated.
//!
//! INTERFACE ONLY: the implementation is being written (see Epic 3).

use crate::php_object::ObjectHandle;
use crate::php_reference::PhpReference;

/// Records a reference cell, so cycles through it can be broken when the
/// request ends.
pub(crate) fn register_reference(php_reference: &PhpReference) {
    let _ = php_reference.downgrade_cell();
}

/// Every object still alive, oldest first: at the end of a request PHP
/// calls their destructors in this order before freeing memory.
pub fn collect_live_object_items() -> Vec<ObjectHandle> {
    todo!()
}

/// Frees what is left at the end of a request, including values kept
/// alive only by reference cycles (`$a->self = $a`, `$x[0] = &$x`).
/// Destructors are not run: call [`collect_live_object_items`] first.
pub fn release_request_memory() {
    todo!()
}
