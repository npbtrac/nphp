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

/// Where a reference's value is in its block, for compiled code.
#[cfg_attr(nphp_runtime, allow(dead_code))]
pub const HELD_VALUE_OFFSET: usize = core::mem::offset_of!(ReferenceBlock, held_value);

/// What a question about a parameter
/// (`CodeInstruction::AskParameter`) does when a reference is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum AskedUse {
    GiveAnswer,
    /// PHP's error: the value is one no variable can be made of.
    RefuseValue,
    /// PHP's warning: `call_user_func` gives values.
    WarnValue,
    /// nphp's own message: it can't make that reference yet.
    RefuseUnbuilt,
}

/// What nphp says of a `FoundArgument` with `is_unbuilt`, or (`is_call`) of a
/// function of PHP's that calls another, itself found by a name.
pub const fn find_unbuilt_text(is_call: bool) -> &'static str {
    if is_call {
        "nphp can't call a function that calls another by a name worked out while the script runs, \
         in a script with a parameter by reference (\"&\"), yet"
    } else {
        "nphp can't give a variable by its name, or an element of what a call gives, to a \
         parameter by reference (\"&\") yet"
    }
}

/// What a call with `...$values` gives by reference: 8 bytes that say which
/// of its values, by their places (the last bit stands for that place and
/// every later one), one byte for the way ([`SpreadSharing::ELEMENT_WAY`]
/// and the others, with [`SpreadSharing::RESULT_MARK`]), then the function's name and those of its parameters,
/// with a 0 before each.
#[derive(Clone, Copy)]
pub struct SpreadSharing<'text> {
    sharing_bytes: &'text [u8],
    sharing_way: u8,
}

impl<'text> SpreadSharing<'text> {
    /// `name(...$values)`: references as the array has them.
    pub const ELEMENT_WAY: u8 = 0;
    /// `call_user_func_array`: a value that is no reference gives a
    /// warning.
    pub const ARRAY_WAY: u8 = 1;
    /// `call_user_func`: each value gives a warning.
    pub const VALUE_WAY: u8 = 2;
    /// The function itself gives a reference.
    const RESULT_MARK: u8 = 0x80;
    /// How many places it tells apart.
    pub const PLACE_COUNT: usize = 63;

    pub fn read_bytes(sharing_bytes: &'text [u8]) -> SpreadSharing<'text> {
        SpreadSharing {
            sharing_bytes,
            sharing_way: sharing_bytes[8] & !Self::RESULT_MARK,
        }
    }

    /// The same function called another way.
    pub fn use_way(self, sharing_way: u8) -> SpreadSharing<'text> {
        SpreadSharing {
            sharing_way,
            ..self
        }
    }

    /// Notes the way it is called.
    #[cfg(nphp_runtime)]
    pub fn write_way(sharing_bytes: &mut [u8], sharing_way: u8) {
        sharing_bytes[8] = sharing_bytes[8] & Self::RESULT_MARK | sharing_way;
    }

    /// Notes whether the function gives a reference (`function &name()`).
    pub fn mark_result(sharing_bytes: &mut [u8], gives_reference: bool) {
        if gives_reference {
            sharing_bytes[8] |= Self::RESULT_MARK;
        }
    }

    /// The place of the function's parameter of this name.
    pub fn find_position(self, parameter_name: &[u8]) -> Option<usize> {
        self.list_names()
            .skip(1)
            .position(|declared_name| declared_name == parameter_name)
    }

    /// The function's name, then those of its parameters.
    fn list_names(self) -> impl Iterator<Item = &'text [u8]> {
        self.sharing_bytes[9..].split(|&name_byte| name_byte == 0)
    }

    pub fn is_shared(self, argument_position: usize) -> bool {
        let place_number = argument_position.min(Self::PLACE_COUNT);
        self.sharing_bytes[place_number / 8] >> (place_number % 8) & 1 != 0
    }

    pub fn gives_warnings(self) -> bool {
        self.sharing_way != Self::ELEMENT_WAY
    }

    pub fn gives_values(self) -> bool {
        self.sharing_way == Self::VALUE_WAY
    }

    /// PHP's warning for a value where a variable should be.
    pub fn write_warning(
        self,
        argument_position: usize,
        message_writer: &mut dyn core::fmt::Write,
    ) -> core::fmt::Result {
        self.write_argument(argument_position, message_writer)?;
        message_writer.write_str(" must be passed by reference, value given")
    }

    /// PHP's error for one that no variable can be made of.
    pub fn write_refusal(
        self,
        argument_position: usize,
        message_writer: &mut dyn core::fmt::Write,
    ) -> core::fmt::Result {
        self.write_argument(argument_position, message_writer)?;
        message_writer.write_str(" could not be passed by reference")
    }

    fn write_argument(
        self,
        argument_position: usize,
        message_writer: &mut dyn core::fmt::Write,
    ) -> core::fmt::Result {
        let mut name_items = self
            .list_names()
            .map(|name_bytes| core::str::from_utf8(name_bytes).unwrap_or_default());
        let function_name = name_items.next().unwrap_or_default();
        write!(
            message_writer,
            "{function_name}(): Argument #{}",
            argument_position + 1
        )?;
        match name_items.nth(argument_position) {
            Some(parameter_name) => write!(message_writer, " (${parameter_name})"),
            None => Ok(()),
        }
    }
}

#[cfg(not(nphp_runtime))]
std::thread_local! {
    /// How many references this thread's scripts made, and how many uses
    /// more they got: the interpreter looks for a new one among a loop's
    /// variables only when there are more.
    static LINK_COUNT: core::cell::Cell<i64> = const { core::cell::Cell::new(0) };
}

#[cfg(not(nphp_runtime))]
#[inline(always)]
pub fn count_links() -> i64 {
    LINK_COUNT.with(core::cell::Cell::get)
}

#[cfg(not(nphp_runtime))]
#[inline(always)]
pub fn note_link() {
    LINK_COUNT.with(|link_count| link_count.set(link_count.get().wrapping_add(1)));
}

/// Nothing in a compiled program keeps where links are.
#[cfg(nphp_runtime)]
#[inline(always)]
pub fn note_link() {}

const REFERENCE_SIZE: usize = size_of::<ReferenceBlock>();
const _: () = assert!(REFERENCE_SIZE == 24);
// Compiled code counts a reference's uses there.
const _: () = assert!(core::mem::offset_of!(ReferenceBlock, use_count) == 0);

/// One use of a reference. The value it holds is never a reference.
#[repr(transparent)]
pub struct ReferenceValue(NonNull<ReferenceBlock>);

impl ReferenceValue {
    /// A reference used once, with a value; `None` past a memory limit.
    pub fn create_reference(held_value: ItemValue) -> Option<ReferenceValue> {
        let block_address = NonNull::new(allocate_bytes(REFERENCE_SIZE) as *mut ReferenceBlock)?;
        note_link();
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

    /// One use more of it, counted where this is written: for the steps
    /// that share little else. No loop is told of it ([`count_links`]).
    #[cfg_attr(nphp_runtime, allow(dead_code))]
    #[inline(always)]
    pub fn share_quickly(&self) -> ReferenceValue {
        // Safety: the block is live, and what is given is the use counted;
        // the count can't pass its limit ([`count_use`]).
        unsafe { (*self.0.as_ptr()).use_count += 1 };
        ReferenceValue(self.0)
    }

    /// Whether this use is the only one.
    #[cfg(nphp_runtime)]
    #[inline(always)]
    pub fn is_last(&self) -> bool {
        // Safety: the block is live.
        unsafe { (*self.0.as_ptr()).use_count == 1 }
    }

    /// Ends this use, where this is written when there are others.
    #[cfg_attr(nphp_runtime, allow(dead_code))]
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

    /// Whether only two places use it.
    #[inline(always)]
    pub fn is_used_twice(&self) -> bool {
        // Safety: the block is live.
        unsafe { self.0.as_ref().use_count == 2 }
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
    /// The use of a reference a compiled program's cell has (only compiled
    /// programs need the two).
    ///
    /// # Safety
    /// The address is a live reference's, of [`Self::into_address`]; the
    /// use is the caller's to give.
    #[allow(dead_code)]
    pub unsafe fn from_address(block_address: u64) -> ReferenceValue {
        // Safety: the caller's promise.
        ReferenceValue(unsafe { NonNull::new_unchecked(block_address as *mut ReferenceBlock) })
    }

    #[allow(dead_code)]
    pub fn into_address(self) -> u64 {
        let block_address = self.0.as_ptr() as u64;
        core::mem::forget(self);
        block_address
    }
}

/// An array's element that may be a reference.
impl ItemValue {
    /// The element's value: that of its reference, when it is one. No call,
    /// and nothing that could unwind, as many places have a value at hand
    /// then: it would wait on the stack (see the `Clone` of a reference).
    #[inline(always)]
    pub fn see_through(&self) -> &ItemValue {
        match self.view_reference() {
            Some(shared_value) => shared_value.find_value(),
            None => self,
        }
    }

    /// [`Self::see_through`], to change where it is.
    #[inline(always)]
    pub fn see_through_mut(&mut self) -> &mut ItemValue {
        let held_address = match self.view_reference() {
            // Safety: only an address is taken.
            Some(shared_value) => unsafe { shared_value.find_value_mut() as *mut ItemValue },
            None => return self,
        };
        // Safety: the reference is live as long as the element is, and the
        // element is the caller's to change.
        unsafe { &mut *held_address }
    }

    /// Gives the variable, or its reference, a value: `None` never, here.
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub fn write_through(&mut self, new_value: ItemValue) -> Option<()> {
        self.see_through_mut().write_over(new_value);
        Some(())
    }

    /// The element as a copy of its array has it: a reference only one
    /// place uses is a value like any other (PHP's `zend_array_dup`).
    #[inline(always)]
    pub fn copy_item(&self) -> ItemValue {
        if self.is_reference() {
            self.copy_reference(0)
        } else {
            self.clone()
        }
    }

    /// [`Self::copy_item`] of a reference in the array at `array_address`
    /// (0 for a copy of the element alone), which is being copied whole: one
    /// that only this element uses stays a reference when its value is that
    /// array, as in PHP, so that the array and its copy have one element.
    #[cold]
    #[inline(never)]
    pub fn copy_reference(&self, array_address: u64) -> ItemValue {
        match self.view_reference() {
            Some(shared_value)
                if shared_value.is_used_once()
                    && shared_value
                        .find_value()
                        .view_array()
                        .is_none_or(|held_view| held_view.find_address() != array_address) =>
            {
                shared_value.find_value().clone()
            }
            _ => self.clone(),
        }
    }

    /// The value of a reference only this element used; the element as it
    /// is otherwise.
    #[inline(always)]
    pub fn settle_reference(self) -> ItemValue {
        if self.is_reference() {
            self.settle_shared()
        } else {
            self
        }
    }

    #[cold]
    #[inline(never)]
    fn settle_shared(self) -> ItemValue {
        match self.take_reference() {
            Ok(shared_value) => shared_value
                .take_value()
                .unwrap_or_else(ItemValue::create_shared),
            Err(item_value) => item_value,
        }
    }
}

// What both do is apart: a value of any kind is copied and let go of in
// many places, and few are references. Those places give the block in a
// register, not the address of the value, and the calls never unwind (`extern
// "C"`): a value would wait on the stack for either, written there in parts
// and read whole, which the processor is slow at.
impl Clone for ReferenceValue {
    #[inline(always)]
    fn clone(&self) -> ReferenceValue {
        // Safety: the block is live, and the copy is the use counted.
        unsafe { count_use(self.0) };
        ReferenceValue(self.0)
    }
}

impl Drop for ReferenceValue {
    #[inline(always)]
    fn drop(&mut self) {
        // Safety: the block is live until its last use ends, and this one
        // ends here.
        unsafe { end_use(self.0) };
    }
}

/// One use more of a reference.
///
/// # Safety
/// The block is live.
#[cold]
#[inline(never)]
unsafe extern "C" fn count_use(block_address: NonNull<ReferenceBlock>) {
    // The variable that gets it may be one a loop took for a plain one.
    note_link();
    // Safety: the caller's promise. The count can't pass its limit: that
    // takes more places than a script's memory has room for.
    unsafe { (*block_address.as_ptr()).use_count += 1 };
}

/// One use less of a reference: with the last, it is freed, then its value
/// is let go of.
///
/// # Safety
/// The block is live, and the use is the caller's to end.
#[cold]
#[inline(never)]
unsafe extern "C" fn end_use(block_address: NonNull<ReferenceBlock>) {
    let block_address = block_address.as_ptr();
    // Safety: the caller's promise; a block with no use left is freed once.
    unsafe {
        (*block_address).use_count -= 1;
        if (*block_address).use_count == 0 {
            let held_value = core::ptr::read(&raw const (*block_address).held_value);
            release_bytes(block_address as *mut u8, REFERENCE_SIZE);
            drop(held_value);
        }
    }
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
