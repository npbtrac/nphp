//! A closure: a function as a value, with the variables it took from
//! outside (`use`, `fn`) and its own `static` ones, counted as an array
//! is (dev-docs/06-memory-design.md). Both modes compile this file, each
//! with its own values (`array_items.rs`).

use core::marker::PhantomData;
use core::ptr::NonNull;

use crate::array_items::{ItemValue, allocate_bytes, release_bytes};

/// A closure's block: 24 bytes, then 16 for each value it keeps.
#[repr(C)]
struct ClosureBlock {
    use_count: u32,
    value_count: u32,
    /// The number of its function, as a call by name finds one
    /// ([`crate::value_rules::find_named_function`]).
    function_number: i64,
    /// The program the number is of ([`ClosureView::find_program`]).
    program_mark: u32,
    /// Whether it is a named function turned into a value (`strlen(...)`).
    is_named: bool,
    /// Whether it lacks a value: an arrow function takes along no variable
    /// that has none.
    lacks_value: bool,
    /// Always 0: compiled code reads the last eight bytes as one.
    unused_bytes: [u8; 2],
}

const HEADER_SIZE: usize = size_of::<ClosureBlock>();
const VALUE_SIZE: usize = 16;
const _: () = assert!(HEADER_SIZE == 24 && size_of::<ItemValue>() == VALUE_SIZE);
const _: () = assert!(core::mem::offset_of!(ClosureBlock, is_named) == 20);
// Compiled code counts a closure's uses there.
const _: () = assert!(core::mem::offset_of!(ClosureBlock, use_count) == 0);

/// Where compiled code finds a closure's function and its first value.
#[cfg_attr(nphp_runtime, allow(dead_code))]
pub const FUNCTION_NUMBER_OFFSET: usize = core::mem::offset_of!(ClosureBlock, function_number);
#[cfg_attr(nphp_runtime, allow(dead_code))]
pub const PROGRAM_MARK_OFFSET: usize = core::mem::offset_of!(ClosureBlock, program_mark);
#[cfg_attr(nphp_runtime, allow(dead_code))]
pub const FIRST_VALUE_OFFSET: usize = HEADER_SIZE;

/// One use of a closure.
#[repr(transparent)]
pub struct ClosureValue(NonNull<ClosureBlock>);

/// A closure to look at, live as long as the value it was taken from.
#[derive(Clone, Copy)]
pub struct ClosureView<'value>(NonNull<ClosureBlock>, PhantomData<&'value ClosureBlock>);

impl ClosureValue {
    /// A closure used once, whose `value_count` values are unset; `None`
    /// past a memory limit.
    #[inline(always)]
    pub fn create_closure(
        function_number: i64,
        program_mark: u32,
        is_named: bool,
        value_count: usize,
    ) -> Option<ClosureValue> {
        let closure_value = ClosureValue::create_filled(
            (function_number, program_mark, is_named),
            value_count,
            |_| ItemValue::NO_VALUE,
        )?;
        // Each gets its value next ([`Self::write_value`]).
        // Safety: the block is live, and no one looks at it now.
        unsafe { (*closure_value.0.as_ptr()).lacks_value = false };
        Some(closure_value)
    }

    /// A closure used once, of a function (its number, its program's mark
    /// and whether it is named), with what `give_value` gives for each of
    /// its values, in their order; `None` past a memory limit, with none
    /// asked for.
    #[inline(always)]
    pub fn create_filled(
        (function_number, program_mark, is_named): (i64, u32, bool),
        value_count: usize,
        mut give_value: impl FnMut(usize) -> ItemValue,
    ) -> Option<ClosureValue> {
        let block_size = HEADER_SIZE + VALUE_SIZE * value_count;
        let block_address = NonNull::new(allocate_bytes(block_size) as *mut ClosureBlock)?;
        let mut lacks_value = false;
        // Safety: the block was just given, with room for the header and
        // the values.
        unsafe {
            for value_index in 0..value_count {
                let given_value = give_value(value_index);
                lacks_value |= given_value.is_unset();
                find_value_place(block_address, value_index).write(given_value);
            }
            block_address.write(ClosureBlock {
                use_count: 1,
                value_count: value_count as u32,
                function_number,
                program_mark,
                is_named,
                lacks_value,
                unused_bytes: [0; 2],
            });
        }
        Some(ClosureValue(block_address))
    }

    /// Ends this use, where this is written when there are others.
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub fn end_quickly(self) {
        // Safety: the block is live; the use that isn't dropped is counted
        // off here, and is not the last.
        unsafe {
            let block_address = self.0.as_ptr();
            if (*block_address).use_count > 1 {
                (*block_address).use_count -= 1;
                core::mem::forget(self);
            }
        }
    }

    /// One use more of it, counted where this is written.
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub fn share_quickly(&self) -> ClosureValue {
        // Safety: the block is live, and what is given is the use counted;
        // the count can't pass its limit ([`count_use`]).
        unsafe { (*self.0.as_ptr()).use_count += 1 };
        ClosureValue(self.0)
    }

    pub fn find_view(&self) -> ClosureView<'_> {
        ClosureView(self.0, PhantomData)
    }

    /// Gives a closure's value a new one; the old one is let go of last.
    pub fn write_value(&self, value_index: usize, new_value: ItemValue) {
        assert!(value_index < self.find_view().count_values());
        if new_value.is_unset() {
            // Safety: the block is live, and no one looks at it now.
            unsafe { (*self.0.as_ptr()).lacks_value = true };
        }
        // Safety: the place is one of the block's, and no one looks at it
        // while it changes: a script has one thread.
        let old_value =
            unsafe { core::ptr::replace(find_value_place(self.0, value_index), new_value) };
        drop(old_value);
    }

    /// The use of a closure a compiled program's cell has.
    ///
    /// # Safety
    /// The address is a live closure's, of [`Self::into_address`]; the use
    /// is the caller's to give.
    pub unsafe fn from_address(block_address: u64) -> ClosureValue {
        // Safety: the caller's promise.
        ClosureValue(unsafe { NonNull::new_unchecked(block_address as *mut ClosureBlock) })
    }

    pub fn into_address(self) -> u64 {
        let block_address = self.0.as_ptr() as u64;
        core::mem::forget(self);
        block_address
    }
}

impl<'value> ClosureView<'value> {
    /// The closure at an address, to look at.
    ///
    /// # Safety
    /// The address is a live closure's, as long as the view is used.
    pub unsafe fn from_address(block_address: u64) -> ClosureView<'value> {
        // Safety: the caller's promise.
        let block_address = unsafe { NonNull::new_unchecked(block_address as *mut ClosureBlock) };
        ClosureView(block_address, PhantomData)
    }

    pub fn find_address(self) -> u64 {
        self.0.as_ptr() as u64
    }

    pub fn find_number(self) -> i64 {
        // Safety: the block is live while this looks at it.
        unsafe { self.0.as_ref().function_number }
    }

    /// What tells the program its function's number is of from the others:
    /// 0 for the script's own, else that of code that arrived while it ran.
    pub fn find_program(self) -> u32 {
        // Safety: as above.
        unsafe { self.0.as_ref().program_mark }
    }

    /// Whether it is one of the script's own function, `is_named` as given,
    /// with every value it takes along: its function's body can then be
    /// copied where it is called.
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub fn calls_function(self, function_index: u32, is_named: bool) -> bool {
        // Safety: as above.
        let closure_block = unsafe { self.0.as_ref() };
        closure_block.function_number == i64::from(function_index)
            && closure_block.program_mark == 0
            && closure_block.is_named == is_named
            && !closure_block.lacks_value
    }

    pub fn is_named(self) -> bool {
        // Safety: as above.
        unsafe { self.0.as_ref().is_named }
    }

    pub fn count_values(self) -> usize {
        // Safety: as above.
        unsafe { self.0.as_ref().value_count as usize }
    }

    pub fn find_value(self, value_index: usize) -> &'value ItemValue {
        assert!(value_index < self.count_values());
        // Safety: as above; the place is one of the block's.
        unsafe { &*find_value_place(self.0, value_index) }
    }

    /// One use more of it.
    pub fn share_closure(self) -> ClosureValue {
        // Safety: the block is live, and what is given is the use counted.
        unsafe { count_use(self.0) };
        ClosureValue(self.0)
    }

    /// `===`: whether it is the same one.
    pub fn is_same_closure(self, other_view: ClosureView<'_>) -> bool {
        self.0 == other_view.0
    }

    /// `==`: whether it is the same one, or both are the same named
    /// function turned into a value (`strlen(...)`), which a function
    /// without a name never is.
    pub fn is_equal_closure(self, other_view: ClosureView<'_>) -> bool {
        self.is_same_closure(other_view)
            || (self.find_number() == other_view.find_number()
                && self.find_program() == other_view.find_program()
                && self.is_named())
    }
}

/// Where a value of a closure is.
///
/// # Safety
/// The block has room for more values than `value_index`.
#[inline(always)]
unsafe fn find_value_place(
    block_address: NonNull<ClosureBlock>,
    value_index: usize,
) -> *mut ItemValue {
    // Safety: the caller's promise.
    unsafe {
        let first_place = (block_address.as_ptr() as *mut u8).add(HEADER_SIZE);
        (first_place as *mut ItemValue).add(value_index)
    }
}

// Apart, with the block in a register, as a reference's are
// (`reference_blocks.rs`).
impl Clone for ClosureValue {
    #[inline(always)]
    fn clone(&self) -> ClosureValue {
        // Safety: the block is live, and the copy is the use counted.
        unsafe { count_use(self.0) };
        ClosureValue(self.0)
    }
}

impl Drop for ClosureValue {
    #[inline(always)]
    fn drop(&mut self) {
        // Safety: the block is live until its last use ends, and this one
        // ends here.
        unsafe { end_use(self.0) };
    }
}

/// One use more of a closure.
///
/// # Safety
/// The block is live.
#[inline(never)]
unsafe extern "C" fn count_use(block_address: NonNull<ClosureBlock>) {
    // Safety: the caller's promise. The count can't pass its limit: that
    // takes more places than a script's memory has room for.
    unsafe { (*block_address.as_ptr()).use_count += 1 };
}

/// One use less of a closure: with the last, its values are let go of,
/// then it is freed.
///
/// # Safety
/// The block is live, and the use is the caller's to end.
#[inline(never)]
unsafe extern "C" fn end_use(block_address: NonNull<ClosureBlock>) {
    // Safety: the caller's promise; a block with no use left is freed once.
    unsafe {
        let closure_block = block_address.as_ptr();
        (*closure_block).use_count -= 1;
        if (*closure_block).use_count != 0 {
            return;
        }
        let value_count = (*closure_block).value_count as usize;
        for value_index in 0..value_count {
            drop(find_value_place(block_address, value_index).read());
        }
        release_bytes(
            closure_block as *mut u8,
            HEADER_SIZE + VALUE_SIZE * value_count,
        );
    }
}

impl PartialEq for ClosureView<'_> {
    fn eq(&self, other_view: &Self) -> bool {
        self.is_same_closure(*other_view)
    }
}

impl core::fmt::Debug for ClosureView<'_> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "Closure({})", self.find_number())
    }
}

impl core::fmt::Debug for ClosureValue {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.find_view().fmt(formatter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script_value::ScriptValue;

    fn create_unnamed(value_count: usize) -> ClosureValue {
        ClosureValue::create_closure(3, 0, false, value_count)
            .expect("there is memory for a closure")
    }

    /// `function () use ($a) {}`, copied: both uses see its value, and
    /// each closure is itself only.
    #[test]
    fn keeps_what_it_took() {
        let first_closure = create_unnamed(2);
        first_closure.write_value(1, ScriptValue::IntegerNumber(7));
        let second_use = first_closure.clone();
        drop(first_closure);
        let closure_view = second_use.find_view();
        assert!(closure_view.find_value(0).is_unset());
        assert_eq!(closure_view.find_value(1).read_whole(), Some(7));
        assert_eq!(
            (closure_view.find_number(), closure_view.find_program()),
            (3, 0)
        );
        let other_closure = create_unnamed(2);
        assert!(!closure_view.is_same_closure(other_closure.find_view()));
        assert!(!closure_view.is_equal_closure(other_closure.find_view()));
    }

    /// `name(...) == name(...)`, which are two values.
    #[test]
    fn compares_named_functions() {
        let [first_closure, second_closure] = [0; 2].map(|_| {
            ClosureValue::create_closure(-5, 0, true, 0).expect("there is memory for a closure")
        });
        let (first_view, second_view) = (first_closure.find_view(), second_closure.find_view());
        assert!(!first_view.is_same_closure(second_view));
        assert!(first_view.is_equal_closure(second_view));
    }
}
