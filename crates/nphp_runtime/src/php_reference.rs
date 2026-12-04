//! PHP references (`&$x`): shared cells.
//!
//! `$b = &$a` makes `$a` and `$b` two names for one cell. The same works
//! for array elements (`$r = &$array['key']`) and object properties. A
//! [`PhpReference`] is that cell: every place bound to it holds a clone of
//! the same handle, and writing through any of them is seen by all.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use crate::php_value::PhpValue;

/// A shared, mutable cell holding one value (never another reference).
#[derive(Clone)]
pub struct PhpReference {
    value_cell: Rc<RefCell<PhpValue>>,
}

impl PhpReference {
    /// Makes a new reference cell holding `initial_value`. A reference
    /// inside `initial_value` is looked through, as references never nest.
    pub fn create_reference(initial_value: PhpValue) -> Self {
        let php_reference = Self {
            value_cell: Rc::new(RefCell::new(initial_value.resolve_reference())),
        };
        crate::request_memory::register_reference(&php_reference);
        php_reference
    }

    /// A copy of the current value (cheap: values are shared handles).
    pub fn get_value(&self) -> PhpValue {
        self.value_cell.borrow().clone()
    }

    /// Replaces the value; everyone bound to this reference sees it.
    pub fn set_value(&self, new_value: PhpValue) {
        let resolved_value = new_value.resolve_reference();
        // Drop the old value after the borrow ends: dropping it may run a
        // destructor that reads this same reference.
        let old_value = self.value_cell.replace(resolved_value);
        drop(old_value);
    }

    /// Changes the value in place, for example to append to an array held
    /// by the reference without copying it.
    pub fn update_value<R>(&self, update_callback: impl FnOnce(&mut PhpValue) -> R) -> R {
        update_callback(&mut self.value_cell.borrow_mut())
    }

    /// Whether both handles are the same cell (`$a` and `$b` after
    /// `$b = &$a`).
    pub fn is_same_reference(&self, other_reference: &PhpReference) -> bool {
        Rc::ptr_eq(&self.value_cell, &other_reference.value_cell)
    }

    /// How many places are bound to this cell. PHP treats a reference
    /// with a count of 1 as a plain value in some places (for example when
    /// copying an array).
    pub fn get_binding_count(&self) -> usize {
        Rc::strong_count(&self.value_cell)
    }

    /// The cell's address: the same for every handle on it while it is
    /// alive (`ReflectionReference::getId()`).
    pub fn get_cell_address(&self) -> usize {
        Rc::as_ptr(&self.value_cell) as *const () as usize
    }

    pub(crate) fn downgrade_cell(&self) -> std::rc::Weak<RefCell<PhpValue>> {
        Rc::downgrade(&self.value_cell)
    }

    /// See [`PhpValue::drop_engine_copy`]: the value in the cell doesn't
    /// become a possible root when other bindings stay.
    pub fn drop_engine_copy(self) {
        let engine_copy = std::mem::ManuallyDrop::new(self);
        // SAFETY: the handle is never used again (it is not dropped), so
        // the `Rc` moves out of it exactly once.
        let value_cell = unsafe { std::ptr::read(&engine_copy.value_cell) };
        drop(value_cell);
    }

    /// The shared cell, for the cycle collector.
    pub(crate) fn get_cell_rc(&self) -> &Rc<RefCell<PhpValue>> {
        &self.value_cell
    }
}

impl Drop for PhpReference {
    #[inline]
    fn drop(&mut self) {
        // Another binding stays: the value in the cell may now be garbage
        // held only by a cycle (php-src's `gc_check_possible_root` on a
        // reference).
        if Rc::strong_count(&self.value_cell) > 1 {
            crate::cycle_collector::add_reference_root(&self.value_cell);
        }
    }
}

impl fmt::Debug for PhpReference {
    fn fmt(&self, output_formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.value_cell.try_borrow() {
            Ok(current_value) => write!(output_formatter, "&{:?}", *current_value),
            Err(_) => write!(output_formatter, "&<in use>"),
        }
    }
}
