//! A reference: one value that several variables and array elements have
//! at once (`$second = &$first`), counted as an array is. Both modes
//! compile this file, each with its own values (`array_items.rs`).

use core::ptr::NonNull;

use crate::array_items::{ItemValue, allocate_bytes, release_bytes};
use crate::value_rules::ValueView;

/// A reference's block: 24 bytes.
#[repr(C)]
struct ReferenceBlock {
    use_count: u32,
    /// For the collector of circles (epic 21).
    collector_marks: u32,
    held_value: ItemValue,
}

const REFERENCE_SIZE: usize = size_of::<ReferenceBlock>();
const _: () = assert!(REFERENCE_SIZE == 24);

/// One use of a reference. The value it holds is never a reference.
pub struct ReferenceValue(NonNull<ReferenceBlock>);

impl ReferenceValue {
    /// A reference used once, with a value; `None` past a memory limit.
    pub fn create_reference(held_value: ItemValue) -> Option<ReferenceValue> {
        let block_address = NonNull::new(allocate_bytes(REFERENCE_SIZE) as *mut ReferenceBlock)?;
        // Safety: the block was just given, for this.
        unsafe {
            block_address.write(ReferenceBlock {
                use_count: 1,
                collector_marks: 0,
                held_value,
            });
        }
        Some(ReferenceValue(block_address))
    }

    #[inline(always)]
    pub fn find_value(&self) -> &ItemValue {
        // Safety: the block is live while this uses it.
        unsafe { &self.0.as_ref().held_value }
    }

    /// Its value, to look at. Apart: every place that looks at a value of
    /// any kind would carry a second look otherwise.
    #[cold]
    #[inline(never)]
    pub fn view_value(&self) -> ValueView<'_> {
        self.find_value().view_value()
    }

    /// Gives the value a new one, and the old one back.
    #[inline(always)]
    pub fn swap_value(&self, new_value: ItemValue) -> ItemValue {
        // Safety: the block is live, and no one looks at its value while
        // it changes: a script has one thread.
        unsafe { core::ptr::replace(&raw mut (*self.0.as_ptr()).held_value, new_value) }
    }

    /// Gives the value a new one. The old one is let go of last: what it
    /// frees may hold this same reference.
    #[inline(always)]
    pub fn replace_value(&self, new_value: ItemValue) {
        drop(self.swap_value(new_value));
    }

    /// The value, to change where it is.
    ///
    /// # Safety
    /// Nothing else looks at the value while it is changed.
    #[inline(always)]
    pub unsafe fn find_value_mut(&self) -> *mut ItemValue {
        // Safety: the block is live; only an address is taken.
        unsafe { &raw mut (*self.0.as_ptr()).held_value }
    }

    /// Whether only one place uses it: it is a value like any other then.
    #[inline(always)]
    pub fn is_used_once(&self) -> bool {
        // Safety: the block is live.
        unsafe { self.0.as_ref().use_count == 1 }
    }

    #[inline(always)]
    pub fn is_same_reference(&self, other_value: &ReferenceValue) -> bool {
        self.0 == other_value.0
    }

    /// The value of a reference nothing else uses, whose block is freed;
    /// the reference back when something does.
    pub fn take_value(self) -> Result<ItemValue, ReferenceValue> {
        if !self.is_used_once() {
            return Err(self);
        }
        let block_address = self.0.as_ptr();
        core::mem::forget(self);
        // Safety: this was the last use; the value is taken once, and the
        // block is of this size.
        unsafe {
            let held_value = core::ptr::read(&raw const (*block_address).held_value);
            release_bytes(block_address as *mut u8, REFERENCE_SIZE);
            Ok(held_value)
        }
    }
}

impl ReferenceValue {
    /// The use of a reference a compiled program's cell has.
    ///
    /// # Safety
    /// The address is a live reference's, of [`Self::into_address`]; the
    /// use is the caller's to give.
    pub unsafe fn from_address(block_address: u64) -> ReferenceValue {
        // Safety: the caller's promise.
        ReferenceValue(unsafe { NonNull::new_unchecked(block_address as *mut ReferenceBlock) })
    }

    pub fn into_address(self) -> u64 {
        let block_address = self.0.as_ptr() as u64;
        core::mem::forget(self);
        block_address
    }
}

// Apart, both: a value of any kind is copied and let go of in many
// places, and few are references.
impl Clone for ReferenceValue {
    #[cold]
    #[inline(never)]
    fn clone(&self) -> ReferenceValue {
        // Safety: the block is live. The count can't pass its limit: that
        // takes more places than a script's memory has room for.
        unsafe { (*self.0.as_ptr()).use_count += 1 };
        ReferenceValue(self.0)
    }
}

impl Drop for ReferenceValue {
    #[cold]
    #[inline(never)]
    fn drop(&mut self) {
        // Safety: the block is live until its last use ends.
        unsafe {
            let use_count = &raw mut (*self.0.as_ptr()).use_count;
            *use_count -= 1;
            if *use_count == 0 {
                release_reference(self.0.as_ptr());
            }
        }
    }
}

/// Frees a reference nothing uses, then lets go of its value.
///
/// # Safety
/// The block has no use left, and is freed once.
#[inline(never)]
unsafe fn release_reference(block_address: *mut ReferenceBlock) {
    // Safety: the caller's promise.
    let held_value = unsafe {
        let held_value = core::ptr::read(&raw const (*block_address).held_value);
        release_bytes(block_address as *mut u8, REFERENCE_SIZE);
        held_value
    };
    drop(held_value);
}

impl core::fmt::Debug for ReferenceValue {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.find_value().view_value().fmt(formatter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script_value::ScriptValue;

    fn create_whole(whole_number: i64) -> ReferenceValue {
        ReferenceValue::create_reference(ScriptValue::IntegerNumber(whole_number))
            .expect("there is memory for a reference")
    }

    /// `$second = &$first; $second = 2;`
    #[test]
    fn shows_every_user_a_new_value() {
        let first_use = create_whole(1);
        let second_use = first_use.clone();
        assert!(first_use.is_same_reference(&second_use) && !first_use.is_used_once());
        second_use.replace_value(ScriptValue::IntegerNumber(2));
        assert_eq!(first_use.find_value().read_whole(), Some(2));
    }

    /// `unset($second)`: the last use has a value like any other.
    #[test]
    fn gives_its_value_to_the_last_user() {
        let first_use = create_whole(5);
        let second_use = first_use.clone();
        let first_use = first_use.take_value().expect_err("it is used twice");
        drop(second_use);
        let held_value = first_use.take_value().expect("it is used once");
        assert_eq!(held_value.read_whole(), Some(5));
    }
}
