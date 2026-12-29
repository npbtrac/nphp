//! A value in interpreter mode: one type for every value a variable can
//! hold, whose type can change at any time (dev-docs/02-values.md).
//!
//! A string is shared, not copied, when it is assigned: [`TextValue`]
//! counts the places that use it, and frees it when the last one lets
//! go. All strings together may hold [`MAX_TEXT_TOTAL`] bytes, as in a
//! compiled program, so a script that would use more stops with an
//! error instead of running out of memory.

use alloc::alloc::{Layout, alloc, dealloc, handle_alloc_error, realloc};
use alloc::vec::Vec;
#[cfg(not(nphp_runtime))]
use core::cell::Cell;
#[cfg(not(nphp_runtime))]
use std::sync::atomic::{AtomicU64, Ordering};

use core::mem::MaybeUninit;
use core::ptr::NonNull;

use crate::array_blocks::ArrayValue;
use crate::closure_blocks::ClosureValue;
use crate::key_texts::{MOST_PACKED_KEY, join_key_word};
use crate::native_layout::MAX_TEXT_TOTAL;
use crate::reference_blocks::ReferenceValue;
use crate::small_blocks::LARGEST_SMALL_SIZE;
use crate::value_rules::{
    ValueView, format_float, format_integer, pack_long_number, pack_short_number,
};

/// A variable's or a temporary value's value. Its type is its first byte,
/// and what it holds the second of its two halves of 8 bytes, but for
/// `false` and `true`, in the byte after the type: the `put_` ways below
/// write the halves themselves.
#[derive(Debug, Default)]
#[repr(u8)]
pub enum ScriptValue {
    /// A variable that has not been given a value yet.
    #[default]
    NoValue = 0,
    NullValue = 1,
    BooleanValue(bool) = 2,
    IntegerNumber(i64) = 3,
    FloatNumber(f64) = 4,
    TextString(TextValue) = 5,
    /// An array (epic 18), shared as a string is.
    ArrayItems(ArrayValue) = 6,
    /// A value other variables or elements have too (`&`, epic 19): in a
    /// variable or an element only, never in a temporary value.
    SharedValue(ReferenceValue) = 7,
    /// A closure (epic 19, story 5), shared as a string is.
    ClosureItem(ClosureValue) = 8,
}

/// A bit for each type a [`ScriptValue`] has.
pub mod type_bits {
    pub const MISSING_BIT: u16 = 1 << 0;
    pub const NULL_BIT: u16 = 1 << 1;
    pub const BOOLEAN_BIT: u16 = 1 << 2;
    pub const INTEGER_BIT: u16 = 1 << 3;
    pub const FLOAT_BIT: u16 = 1 << 4;
    pub const TEXT_BIT: u16 = 1 << 5;
    pub const ARRAY_BIT: u16 = 1 << 6;
    pub const SHARED_BIT: u16 = 1 << 7;
    pub const CLOSURE_BIT: u16 = 1 << 8;
}

impl ScriptValue {
    /// The bit of its type in a set of them ([`type_bits`]).
    #[inline(always)]
    pub fn find_type_bit(&self) -> u16 {
        1 << self.find_type_index()
    }

    /// The number of its type.
    #[inline(always)]
    pub fn find_type_index(&self) -> usize {
        // The numbers of the types: this is a load of the first byte.
        match self {
            ScriptValue::NoValue => 0,
            ScriptValue::NullValue => 1,
            ScriptValue::BooleanValue(_) => 2,
            ScriptValue::IntegerNumber(_) => 3,
            ScriptValue::FloatNumber(_) => 4,
            ScriptValue::TextString(_) => 5,
            ScriptValue::ArrayItems(_) => 6,
            ScriptValue::SharedValue(_) => 7,
            ScriptValue::ClosureItem(_) => 8,
        }
    }
}

impl Clone for ScriptValue {
    /// The value's two halves, each loaded alone. Put together again of
    /// its type and what it holds, a value was often written to the stack
    /// in parts and read from there at once whole, for which the processor
    /// waits until every part is in its cache; one load of both halves
    /// waits just so for a number written right before.
    #[cfg_attr(not(debug_assertions), inline(always))]
    fn clone(&self) -> ScriptValue {
        self.count_use();
        // Safety: the use of its block that the copy is was counted.
        unsafe { core::mem::transmute::<ValueHalves, ScriptValue>(self.read_halves()) }
    }
}

/// The two halves of a [`ScriptValue`], some bytes of which may have no
/// value.
type ValueHalves = [MaybeUninit<u64>; 2];
const _: () = assert!(size_of::<ScriptValue>() == 16 && align_of::<ScriptValue>() == 8);

/// A value on its way from one place to another as its two halves, which
/// stay in the processor's registers: a [`ScriptValue`] that is one of
/// several kinds is put together on the stack. It must be written
/// somewhere: its use of a block isn't given back by itself.
#[must_use]
pub struct SplitValue(ValueHalves);

impl SplitValue {
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub fn create_split(script_value: ScriptValue) -> SplitValue {
        SplitValue(match script_value {
            ScriptValue::IntegerNumber(whole_number) => {
                [MaybeUninit::new(3), MaybeUninit::new(whole_number as u64)]
            }
            ScriptValue::FloatNumber(float_value) => {
                [MaybeUninit::new(4), MaybeUninit::new(float_value.to_bits())]
            }
            ScriptValue::BooleanValue(boolean_value) => [
                MaybeUninit::new(2 | u64::from(boolean_value) << 8),
                MaybeUninit::new(0),
            ],
            ScriptValue::NullValue => [MaybeUninit::new(1), MaybeUninit::new(0)],
            _ => {
                let value_halves = script_value.read_halves();
                core::mem::forget(script_value);
                value_halves
            }
        })
    }

    /// A copy of a value: one use more of its block.
    #[cfg(not(nphp_runtime))]
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub fn copy_value(script_value: &ScriptValue) -> SplitValue {
        script_value.count_use();
        SplitValue(script_value.read_halves())
    }

    /// Writes a value that has no block, in a place that holds nothing.
    ///
    /// # Safety
    /// The value has no block, so that the copy is no use of it, and the
    /// place may be written.
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub unsafe fn copy_plain(&self, item_address: *mut ScriptValue) {
        // Safety: the caller's promise.
        unsafe { item_address.cast::<ValueHalves>().write(self.0) };
    }

    #[cfg_attr(not(debug_assertions), inline(always))]
    pub fn join_value(self) -> ScriptValue {
        // Safety: the halves are a value's, whose use of its block goes
        // with them.
        unsafe { core::mem::transmute::<ValueHalves, ScriptValue>(self.0) }
    }
}

/// A new value in the place of another. The usual way, `*slot = value`,
/// may make the value on the stack, in parts, while the old one is let go
/// of, and then read it whole, for which the processor waits: about as long
/// as a step of the interpreter takes. These write the two halves from its
/// registers, and let go of the old value last.
impl ScriptValue {
    #[cfg_attr(not(any(debug_assertions, nphp_runtime)), inline(always))]
    #[cfg_attr(nphp_runtime, inline(never))]
    pub fn put_unset(&mut self) {
        self.put_halves([MaybeUninit::new(0); 2]);
    }

    #[cfg_attr(not(any(debug_assertions, nphp_runtime)), inline(always))]
    #[cfg_attr(nphp_runtime, inline(never))]
    pub fn put_null(&mut self) {
        self.put_halves([MaybeUninit::new(1), MaybeUninit::new(0)]);
    }

    #[cfg_attr(not(any(debug_assertions, nphp_runtime)), inline(always))]
    #[cfg_attr(nphp_runtime, inline(never))]
    pub fn put_boolean(&mut self, boolean_value: bool) {
        let type_half = 2 | u64::from(boolean_value) << 8;
        self.put_halves([MaybeUninit::new(type_half), MaybeUninit::new(0)]);
    }

    /// Over another whole number, which most are written over, only its 8
    /// bytes.
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub fn put_whole(&mut self, whole_number: i64) {
        if let ScriptValue::IntegerNumber(held_number) = self {
            *held_number = whole_number;
            return;
        }
        self.put_halves([MaybeUninit::new(3), MaybeUninit::new(whole_number as u64)]);
    }

    #[cfg_attr(not(debug_assertions), inline(always))]
    pub fn put_float(&mut self, float_value: f64) {
        if let ScriptValue::FloatNumber(held_float) = self {
            *held_float = float_value;
            return;
        }
        self.put_halves([MaybeUninit::new(4), MaybeUninit::new(float_value.to_bits())]);
    }

    #[cfg_attr(not(any(debug_assertions, nphp_runtime)), inline(always))]
    #[cfg_attr(nphp_runtime, inline(never))]
    pub fn put_text(&mut self, text_value: TextValue) {
        let block_address = text_value.0.as_ptr() as u64;
        core::mem::forget(text_value);
        self.put_halves([MaybeUninit::new(5), MaybeUninit::new(block_address)]);
    }

    #[cfg_attr(not(any(debug_assertions, nphp_runtime)), inline(always))]
    #[cfg_attr(nphp_runtime, inline(never))]
    pub fn put_array(&mut self, array_value: ArrayValue) {
        let block_address = array_value.into_address();
        self.put_halves([MaybeUninit::new(6), MaybeUninit::new(block_address)]);
    }

    /// Any value.
    #[cfg_attr(not(any(debug_assertions, nphp_runtime)), inline(always))]
    #[cfg_attr(nphp_runtime, inline(never))]
    pub fn write_over(&mut self, new_value: ScriptValue) {
        match new_value {
            ScriptValue::IntegerNumber(whole_number) => self.put_whole(whole_number),
            ScriptValue::FloatNumber(float_value) => self.put_float(float_value),
            _ => {
                let new_halves = new_value.read_halves();
                core::mem::forget(new_value);
                self.put_halves(new_halves);
            }
        }
    }

    /// [`ScriptValue::write_over`] of a value in its halves.
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub fn write_split(&mut self, split_value: SplitValue) {
        self.put_halves(split_value.0);
    }

    /// Any value, where the caller has let go of the old one or knows that
    /// it needs none: nothing is asked of it.
    #[cfg_attr(not(any(debug_assertions, nphp_runtime)), inline(always))]
    #[cfg_attr(nphp_runtime, inline(never))]
    pub fn write_unheld(&mut self, new_value: ScriptValue) {
        let new_halves = SplitValue::create_split(new_value).0;
        // Safety: the place is this value's, and the halves are a value's.
        unsafe {
            core::ptr::from_mut(self)
                .cast::<ValueHalves>()
                .write(new_halves);
        }
    }

    /// One use more of its block, when it has one: that of a copy of its
    /// bytes.
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub fn count_use(&self) {
        match self {
            ScriptValue::TextString(text_value) => core::mem::forget(text_value.clone()),
            ScriptValue::ArrayItems(array_value) => core::mem::forget(array_value.clone()),
            ScriptValue::SharedValue(shared_value) => core::mem::forget(shared_value.clone()),
            ScriptValue::ClosureItem(closure_value) => core::mem::forget(closure_value.clone()),
            ScriptValue::NoValue
            | ScriptValue::NullValue
            | ScriptValue::BooleanValue(_)
            | ScriptValue::IntegerNumber(_)
            | ScriptValue::FloatNumber(_) => {}
        }
    }

    /// The value at a place, which is read no more.
    ///
    /// # Safety
    /// The place holds a value, whose use of its block goes with it.
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub unsafe fn take_from(value_place: *const ScriptValue) -> ScriptValue {
        // Safety: the caller's promise.
        unsafe { core::mem::transmute::<ValueHalves, ScriptValue>((*value_place).read_halves()) }
    }

    /// The value, with [`ScriptValue::NoValue`] left in its place.
    #[cfg_attr(not(any(debug_assertions, nphp_runtime)), inline(always))]
    #[cfg_attr(nphp_runtime, inline(never))]
    pub fn take_value(&mut self) -> ScriptValue {
        let value_halves = self.read_halves();
        // Safety: the type is the first byte, and this value's block goes
        // with the halves.
        unsafe {
            core::ptr::from_mut(self).cast::<u8>().write(0);
            core::mem::transmute::<ValueHalves, ScriptValue>(value_halves)
        }
    }

    /// The value where there is none yet: in halves too.
    ///
    /// # Safety
    /// The place is the caller's to write, and what it holds needs no
    /// letting go of.
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub unsafe fn write_new(self, value_place: *mut ScriptValue) {
        let value_halves = self.read_halves();
        core::mem::forget(self);
        // Safety: the caller's promise.
        unsafe { value_place.cast::<ValueHalves>().write(value_halves) };
    }

    /// A copy of another value: one use more of its block.
    #[cfg_attr(not(any(debug_assertions, nphp_runtime)), inline(always))]
    #[cfg_attr(nphp_runtime, inline(never))]
    pub fn put_copy(&mut self, source_value: &ScriptValue) {
        source_value.count_use();
        self.put_halves(source_value.read_halves());
    }

    /// Its halves, the type loaded as the byte it is: one written just now
    /// may have been written as that byte or as a half, and a load of the
    /// byte waits for neither. Volatile only keeps the compiler from making
    /// one load of the two.
    #[cfg_attr(not(debug_assertions), inline(always))]
    fn read_halves(&self) -> ValueHalves {
        let value_start = core::ptr::from_ref(self);
        // Safety: the type is the first byte (`repr(u8)`), and the second
        // half may be read as bytes that may have no value.
        let (type_byte, second_half) = unsafe {
            (
                value_start.cast::<u8>().read(),
                value_start
                    .cast::<MaybeUninit<u64>>()
                    .add(1)
                    .read_volatile(),
            )
        };
        let type_half = match self {
            ScriptValue::BooleanValue(boolean_value) => {
                u64::from(type_byte) | u64::from(*boolean_value) << 8
            }
            _ => u64::from(type_byte),
        };
        [MaybeUninit::new(type_half), second_half]
    }

    /// The halves are a value's, one use of whose block is the caller's to
    /// give.
    #[cfg_attr(not(debug_assertions), inline(always))]
    fn put_halves(&mut self, new_halves: ValueHalves) {
        let is_counted = matches!(
            self,
            ScriptValue::TextString(_)
                | ScriptValue::ArrayItems(_)
                | ScriptValue::SharedValue(_)
                | ScriptValue::ClosureItem(_)
        );
        let old_halves = is_counted.then(|| self.read_halves());
        // Safety: the place is this value's, whose own bytes are let go of
        // when it counts, once, after the new ones took their place.
        unsafe {
            core::ptr::from_mut(self)
                .cast::<ValueHalves>()
                .write(new_halves);
            if let Some(old_halves) = old_halves {
                drop(core::mem::transmute::<ValueHalves, ScriptValue>(old_halves));
            }
        }
    }
}

/// nphp doesn't build when a value of a script could be handed to another
/// thread, or be seen by two: the counts of uses are plain numbers, which
/// two threads would get wrong. For a type that is `Send` or `Sync`, `_`
/// below could be more than one marker, which is an error.
trait StaysInThread<Marker> {
    const IS_CHECKED: () = ();
}
struct SentMarker;
struct SharedMarker;
impl<AnyValue> StaysInThread<()> for AnyValue {}
impl<SentValue: Send> StaysInThread<SentMarker> for SentValue {}
impl<SharedValue: Sync> StaysInThread<SharedMarker> for SharedValue {}
const _: () = <ScriptValue as StaysInThread<_>>::IS_CHECKED;
const _: () = <TextValue as StaysInThread<_>>::IS_CHECKED;
const _: () = <ArrayValue as StaysInThread<_>>::IS_CHECKED;
// A compiled program has one thread, and its cells are plain numbers.
#[cfg(not(nphp_runtime))]
const _: () = <crate::array_items::ItemValue as StaysInThread<_>>::IS_CHECKED;

impl ScriptValue {
    /// The value as the rules see it; no value is `null`.
    #[inline(always)]
    pub fn view_value(&self) -> ValueView<'_> {
        match self {
            ScriptValue::NoValue | ScriptValue::NullValue => ValueView::NullValue,
            ScriptValue::BooleanValue(boolean_value) => ValueView::BooleanValue(*boolean_value),
            ScriptValue::IntegerNumber(integer_value) => ValueView::IntegerNumber(*integer_value),
            ScriptValue::FloatNumber(float_value) => ValueView::FloatNumber(*float_value),
            ScriptValue::TextString(text_value) => ValueView::TextBytes(text_value.find_bytes()),
            ScriptValue::ArrayItems(array_value) => ValueView::ArrayItems(array_value.find_view()),
            ScriptValue::SharedValue(shared_value) => shared_value.view_value(),
            ScriptValue::ClosureItem(closure_value) => {
                ValueView::ClosureItem(closure_value.find_view())
            }
        }
    }

    /// A whole number; `None` for any other value.
    #[inline(always)]
    pub fn view_integer(&self) -> Option<i64> {
        match self {
            ScriptValue::IntegerNumber(integer_value) => Some(*integer_value),
            _ => None,
        }
    }

    /// The bytes of a string; `None` for any other value.
    #[inline(always)]
    pub fn view_text(&self) -> Option<&[u8]> {
        match self {
            ScriptValue::TextString(text_value) => Some(text_value.find_bytes()),
            _ => None,
        }
    }
}

/// Nothing a script holds can be handed to another thread: the counts of
/// uses are plain numbers (dev-docs/06-memory-design.md). If a value ever
/// could, both `check_thread` below would fit and nphp would not build.
const _: () = {
    trait StaysOnThread<Marker> {
        fn check_thread() {}
    }
    struct CrossesThreads;
    impl<Kept: ?Sized> StaysOnThread<()> for Kept {}
    impl<Kept: ?Sized + Send> StaysOnThread<CrossesThreads> for Kept {}
    let _ = <ScriptValue as StaysOnThread<_>>::check_thread;
    let _ = <TextValue as StaysOnThread<_>>::check_thread;
    let _ = <ArrayValue as StaysOnThread<_>>::check_thread;
};

/// A string: its bytes, shared by every place that uses it.
///
/// One block of memory, of which the string's length says all: 4 bytes
/// of how many places use it, 1 of its form, then
///
/// - up to [`TINY_TEXT_SIZE`] bytes, the string's own, in a block of 16
///   bytes (PHP's is 32 for such a string, and 40 past 7 bytes);
/// - up to [`SHORT_TEXT_SIZE`] bytes, the same in a block of 32;
/// - for a longer one ([`LONG_FORM`]) its length, in the block's bytes 8
///   to 15, and its bytes after them.
///
/// The form of the first two is their length, and the bytes they don't
/// use are 0. A string is never in a larger block than its length asks
/// for, so two equal strings are the same from the form on. (Improvement
/// 18.3: until then every string was a block of 32 bytes at least, and
/// one over 22 bytes had a second block.)
pub struct TextValue(NonNull<TextHead>);

/// The first 16 bytes of a string's block.
#[repr(C, align(8))]
struct TextHead {
    use_count: core::cell::Cell<u32>,
    /// The form, and the first 3 bytes of a string that is not long.
    form_word: u32,
    /// The next 8 bytes, or a long string's length.
    next_word: u64,
}

const HEAD_SIZE: usize = 16;
const _: () = assert!(size_of::<TextHead>() == HEAD_SIZE);

/// Where the form is in the block, and the bytes of a string that is not
/// long: in the order a number is kept in memory, lowest byte first.
const FORM_OFFSET: usize = 4;
const INLINE_OFFSET: usize = FORM_OFFSET + 1;
const _: () = assert!(cfg!(target_endian = "little"));

/// The most bytes of a string in a block of 16 bytes.
const TINY_TEXT_SIZE: usize = HEAD_SIZE - INLINE_OFFSET;
/// The most bytes of a string whose block has nothing else but its count
/// and its form: a block of 32 bytes.
const SHORT_TEXT_SIZE: usize = 2 * HEAD_SIZE - INLINE_OFFSET;
/// The form of a longer string.
const LONG_FORM: u8 = 0xFF;

/// The bytes of the block of a string of `text_length` bytes.
#[inline(always)]
const fn find_text_size(text_length: usize) -> usize {
    if text_length <= TINY_TEXT_SIZE {
        HEAD_SIZE
    } else if text_length <= SHORT_TEXT_SIZE {
        2 * HEAD_SIZE
    } else {
        HEAD_SIZE + text_length
    }
}

/// The layout of a block of `block_size` bytes: at most
/// [`MAX_TEXT_TOTAL`] and a head, so it is one.
#[inline(always)]
fn find_text_layout(block_size: usize) -> Layout {
    // Safety: 8 is a power of two, and the size is far below the most a
    // layout has.
    unsafe { Layout::from_size_align_unchecked(block_size, 8) }
}

/// A block for a string of `text_length` bytes, used by one place, its
/// form written and all the bytes of a string that is not long 0.
#[inline(always)]
fn take_text_block(text_length: usize) -> NonNull<TextHead> {
    match try_text_block(text_length) {
        Some(text_head) => text_head,
        None => handle_alloc_error(find_text_layout(find_text_size(text_length))),
    }
}

/// [`take_text_block`]; `None` when the system has no memory for it.
#[inline(always)]
fn try_text_block(text_length: usize) -> Option<NonNull<TextHead>> {
    let block_layout = find_text_layout(find_text_size(text_length));
    // Safety: the size isn't 0.
    let text_head = NonNull::new(unsafe { alloc(block_layout) } as *mut TextHead)?;
    let is_long = text_length > SHORT_TEXT_SIZE;
    // Safety: the block was just given, is on 8 bytes, and has a head;
    // one of a short string has as many bytes again.
    unsafe {
        text_head.write(TextHead {
            use_count: core::cell::Cell::new(1),
            form_word: if is_long {
                u32::from(LONG_FORM)
            } else {
                text_length as u32
            },
            next_word: if is_long { text_length as u64 } else { 0 },
        });
        if !is_long && text_length > TINY_TEXT_SIZE {
            text_head.add(1).cast::<[u64; 2]>().write([0; 2]);
        }
    }
    Some(text_head)
}

impl TextValue {
    /// How many places use the string.
    #[inline(always)]
    fn count_text_uses(&self) -> u32 {
        // Safety: the block is live while this uses it.
        unsafe { self.0.as_ref() }.use_count.get()
    }

    /// The string's form: its length, or [`LONG_FORM`].
    #[inline(always)]
    fn read_form(&self) -> u8 {
        // Safety: as above.
        unsafe { (*self.0.as_ptr()).form_word as u8 }
    }

    /// The string's length, when this is the only place that uses it and
    /// it is not a long one: its block may be written over.
    #[inline(always)]
    fn find_own_short(&self) -> Option<usize> {
        let text_form = self.read_form();
        (text_form != LONG_FORM && self.count_text_uses() == 1).then_some(usize::from(text_form))
    }

    /// The block's own bytes from `byte_offset` on.
    #[inline(always)]
    fn find_block_bytes(&self, byte_offset: usize) -> *mut u8 {
        // Safety: every offset asked for is one inside the block.
        unsafe { (self.0.as_ptr() as *mut u8).add(byte_offset) }
    }

    /// The string's bytes to change, when this is the only place that
    /// uses it.
    #[inline(always)]
    fn find_own_bytes(&mut self) -> Option<&mut [u8]> {
        if self.count_text_uses() != 1 {
            return None;
        }
        let text_bytes = self.find_bytes();
        let (bytes_start, text_length) = (text_bytes.as_ptr() as *mut u8, text_bytes.len());
        // Safety: the string's own bytes; no other place can read them
        // while they are changed.
        Some(unsafe { core::slice::from_raw_parts_mut(bytes_start, text_length) })
    }

    /// Writes a string of at most 16 bytes, with 0 after its last one,
    /// over the whole block, which is one for its length.
    ///
    /// # Safety
    /// Nothing else uses the block.
    #[inline(always)]
    unsafe fn write_packed(&mut self, packed_bytes: u128, text_length: usize) {
        // Safety: the caller's promise; the block of more bytes than a
        // tiny string has is 32 bytes.
        unsafe {
            let text_head = self.0.as_ptr();
            (*text_head).form_word = text_length as u32 | (packed_bytes as u32) << 8;
            (*text_head).next_word = (packed_bytes >> 24) as u64;
            if text_length > TINY_TEXT_SIZE {
                text_head
                    .add(1)
                    .cast::<[u64; 2]>()
                    .write([(packed_bytes >> 88) as u64, 0]);
            }
        }
    }

    /// Writes `text_items` one after the other as the whole string.
    ///
    /// # Safety
    /// Nothing else uses the block, which is one for all their bytes, and
    /// none of them is in it.
    #[inline(always)]
    unsafe fn write_items(&mut self, text_items: &[&[u8]], joined_length: usize) {
        // Safety: the caller's promise; the bytes from here on are as
        // many as the string has.
        unsafe {
            if joined_length > SHORT_TEXT_SIZE {
                let mut next_bytes = self.find_block_bytes(HEAD_SIZE);
                for part_bytes in text_items {
                    core::ptr::copy_nonoverlapping(
                        part_bytes.as_ptr(),
                        next_bytes,
                        part_bytes.len(),
                    );
                    next_bytes = next_bytes.add(part_bytes.len());
                }
                return;
            }
            let inline_bytes = core::slice::from_raw_parts_mut(
                self.find_block_bytes(INLINE_OFFSET),
                joined_length,
            );
            write_part_bytes(inline_bytes, text_items);
        }
    }

    /// Frees the block its last use let go of. A function of its own:
    /// in the code of every place that lets go of a value, it made the
    /// interpreter's loops longer and slower. It never unwinds, as the one
    /// that frees an array doesn't.
    ///
    /// # Safety
    /// Nothing uses the block, which is freed once.
    #[inline(never)]
    unsafe extern "C" fn free_text_block(text_head: NonNull<TextHead>) {
        // Safety: the caller's promise; the block was taken for the
        // length it says.
        unsafe {
            let text_form = (*text_head.as_ptr()).form_word as u8;
            let text_length = if text_form == LONG_FORM {
                (*text_head.as_ptr()).next_word as usize
            } else {
                usize::from(text_form)
            };
            dealloc(
                text_head.as_ptr() as *mut u8,
                find_text_layout(find_text_size(text_length)),
            );
            release_text_bytes(text_length as u64);
        }
    }

    /// Whether both are the same string in memory, so that copying one
    /// over the other changes nothing.
    #[inline(always)]
    pub fn is_same_block(&self, other_text: &TextValue) -> bool {
        self.0 == other_text.0
    }
}

impl Clone for TextValue {
    #[cfg_attr(not(debug_assertions), inline(always))]
    fn clone(&self) -> TextValue {
        // Safety: the block is live while this uses it.
        let use_count = unsafe { &self.0.as_ref().use_count };
        // Each use is 8 bytes at least of memory that is counted, of
        // which a script has 1 GiB: 4 bytes hold their count.
        use_count.set(use_count.get() + 1);
        TextValue(self.0)
    }
}

impl TextValue {
    /// So many uses more, or less, of the string: one stays at least.
    #[inline(always)]
    pub fn count_uses(&self, added_count: i32) {
        // Safety: the block is live while this uses it.
        let use_count = unsafe { &self.0.as_ref().use_count };
        use_count.set(use_count.get().wrapping_add_signed(added_count));
    }

    /// Ends this use of the string when it is not the last one: `false`,
    /// with nothing done, when it is. This is then no string any more, and
    /// is not dropped.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn release_shared(&self) -> bool {
        // Safety: the block is live while this uses it.
        let use_count = unsafe { &self.0.as_ref().use_count };
        let is_shared = use_count.get() > 1;
        if is_shared {
            use_count.set(use_count.get() - 1);
        }
        is_shared
    }
}

impl Drop for TextValue {
    #[inline(always)]
    fn drop(&mut self) {
        // Safety: the block is live while this uses it; the last use
        // frees it.
        unsafe {
            let use_count = &self.0.as_ref().use_count;
            let left_count = use_count.get() - 1;
            use_count.set(left_count);
            if left_count == 0 {
                TextValue::free_text_block(self.0);
            }
        }
    }
}

impl core::fmt::Debug for TextValue {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_tuple("TextValue")
            .field(&self.find_bytes())
            .finish()
    }
}

/// How many bytes [`GatheredText`] has room for.
const GATHERED_TEXT_SIZE: usize = 128;

/// The parts of a string put one after the other before it is written:
/// each is copied whole, with no test of how long it is, and the bytes
/// past the last one are 0.
///
/// How long it is, each call is told and says: a number in memory beside
/// the bytes would be written and read again for every part, as the rare
/// parts are added by functions that are given the bytes.
pub struct GatheredText {
    text_bytes: [u8; GATHERED_TEXT_SIZE],
}

impl Default for GatheredText {
    #[inline(always)]
    fn default() -> GatheredText {
        GatheredText {
            text_bytes: [0; GATHERED_TEXT_SIZE],
        }
    }
}

impl GatheredText {
    /// Adds a string after the first `text_length` bytes and gives how many
    /// there are then: `None`, with nothing done, when it has no room.
    #[inline(always)]
    pub fn push_text(&mut self, text_length: usize, text_value: &TextValue) -> Option<usize> {
        /// All the bytes a block of this size has for its string: those
        /// it doesn't use are 0.
        #[inline(always)]
        fn copy_inline<const N: usize>(free_bytes: &mut [u8], text_value: &TextValue) -> bool {
            let Some(part_target) = free_bytes.first_chunk_mut::<N>() else {
                return false;
            };
            // Safety: the string's block has `N` bytes after its form.
            *part_target = unsafe { *text_value.find_block_bytes(INLINE_OFFSET).cast::<[u8; N]>() };
            true
        }
        let text_form = text_value.read_form();
        if text_form == LONG_FORM {
            return self.push_bytes(text_length, text_value.find_bytes());
        }
        let free_bytes = self.text_bytes.get_mut(text_length..)?;
        let is_copied = if usize::from(text_form) <= TINY_TEXT_SIZE {
            copy_inline::<TINY_TEXT_SIZE>(free_bytes, text_value)
        } else {
            copy_inline::<SHORT_TEXT_SIZE>(free_bytes, text_value)
        };
        is_copied.then_some(text_length + usize::from(text_form))
    }

    /// [`GatheredText::push_text`] of any bytes.
    #[inline(never)]
    fn push_bytes(&mut self, text_length: usize, part_bytes: &[u8]) -> Option<usize> {
        let new_length = text_length + part_bytes.len();
        self.text_bytes
            .get_mut(text_length..new_length)?
            .copy_from_slice(part_bytes);
        Some(new_length)
    }

    /// Adds a whole number in decimal, as [`GatheredText::push_text`].
    #[inline(always)]
    pub fn push_number(&mut self, text_length: usize, whole_number: i64) -> Option<usize> {
        if let Ok(group_number @ 0..=9999) = u32::try_from(whole_number) {
            let digit_target = self
                .text_bytes
                .get_mut(text_length..)
                .and_then(|free_bytes| free_bytes.first_chunk_mut::<4>())?;
            let (digit_bytes, digit_count) = pack_short_number(group_number);
            *digit_target = digit_bytes;
            return Some(text_length + digit_count);
        }
        self.push_long_number(text_length, whole_number)
    }

    /// [`GatheredText::push_number`] of any number.
    #[inline(never)]
    fn push_long_number(&mut self, text_length: usize, whole_number: i64) -> Option<usize> {
        let mut integer_buffer = [0; 20];
        self.push_bytes(
            text_length,
            format_integer(whole_number, &mut integer_buffer),
        )
    }

    /// Adds a float as PHP writes it, as [`GatheredText::push_text`]; NAN,
    /// which warns, is not added.
    #[inline(never)]
    pub fn push_float(&mut self, text_length: usize, float_number: f64) -> Option<usize> {
        let mut float_buffer = [0; 32];
        let float_bytes = format_float(float_number, &mut float_buffer).ok()?;
        self.push_bytes(text_length, float_bytes)
    }

    /// The first `text_length` bytes.
    #[inline(always)]
    pub fn find_bytes(&self, text_length: usize) -> &[u8] {
        &self.text_bytes[..text_length.min(GATHERED_TEXT_SIZE)]
    }
}

/// The bytes the live strings of this process hold, with the bytes each
/// thread has taken ahead ([`SPARE_TEXT_BYTES`]). It never goes past
/// [`MAX_TEXT_TOTAL`].
#[cfg(not(nphp_runtime))]
static LIVE_TEXT_BYTES: AtomicU64 = AtomicU64::new(0);

/// How many bytes a thread takes ahead at a time, so most strings are
/// counted without touching [`LIVE_TEXT_BYTES`] (an atomic update costs
/// about as much as the rest of making a short string).
#[cfg(not(nphp_runtime))]
const SPARE_BATCH_SIZE: u64 = crate::script_memory::SPARE_MEMORY_SIZE;

#[cfg(not(nphp_runtime))]
thread_local! {
    /// The bytes this thread has counted in [`LIVE_TEXT_BYTES`] but not
    /// used yet. A string is freed on the thread that made it (its
    /// block does not cross threads), so its bytes come back here.
    static SPARE_TEXT_BYTES: SpareBytes = const { SpareBytes(Cell::new(0)) };
}

#[cfg(test)]
thread_local! {
    /// The bytes of the strings this thread holds, for the tests: other
    /// tests' threads change the shared count at any time.
    static THREAD_TEXT_BYTES: Cell<u64> = const { Cell::new(0) };
}

/// The bytes of the strings and arrays this thread holds.
#[cfg(test)]
pub fn count_thread_bytes() -> u64 {
    THREAD_TEXT_BYTES.with(Cell::get)
}

/// A thread's spare bytes: given back when the thread ends.
#[cfg(not(nphp_runtime))]
struct SpareBytes(Cell<u64>);

#[cfg(not(nphp_runtime))]
impl Drop for SpareBytes {
    fn drop(&mut self) {
        LIVE_TEXT_BYTES.fetch_sub(self.0.get(), Ordering::Relaxed);
    }
}

/// Counts `text_length` more bytes of strings: `false` when they pass
/// the script's memory limit (epic 16, story 5) or all strings would
/// hold more than [`MAX_TEXT_TOTAL`] bytes. Bytes another thread has
/// taken ahead (64 KiB at most) count as used. A thread's spare bytes
/// are counted in both, so most strings touch only them.
#[cfg(not(nphp_runtime))]
#[inline]
fn reserve_text_bytes(text_length: u64) -> bool {
    let reserve_spare = |spare_bytes: &SpareBytes| {
        let spare_count = spare_bytes.0.get();
        if text_length <= spare_count {
            spare_bytes.0.set(spare_count - text_length);
            return true;
        }
        match take_text_bytes(text_length - spare_count, text_length) {
            Some(taken_count) => {
                spare_bytes.0.set(spare_count + taken_count - text_length);
                true
            }
            None => false,
        }
    };
    SPARE_TEXT_BYTES
        .try_with(reserve_spare)
        .unwrap_or_else(|_| {
            // The thread is ending: count the bytes directly.
            if !crate::script_memory::reserve_memory(text_length) {
                return false;
            }
            let update_result =
                LIVE_TEXT_BYTES.try_update(Ordering::Relaxed, Ordering::Relaxed, |live_bytes| {
                    (text_length <= MAX_TEXT_TOTAL - live_bytes).then_some(live_bytes + text_length)
                });
            if update_result.is_err() {
                crate::script_memory::release_memory(text_length);
            }
            update_result.is_ok()
        })
}

/// Counts `missing_count` bytes for a string of `text_length`, and a
/// batch ahead when both counts leave room: the bytes it counted.
#[cfg(not(nphp_runtime))]
#[cold]
#[inline(never)]
fn take_text_bytes(missing_count: u64, text_length: u64) -> Option<u64> {
    let script_count =
        crate::script_memory::reserve_memory_ahead(missing_count, SPARE_BATCH_SIZE, text_length)?;
    let mut taken_count = script_count;
    let update_result =
        LIVE_TEXT_BYTES.try_update(Ordering::Relaxed, Ordering::Relaxed, |live_bytes| {
            let free_count = MAX_TEXT_TOTAL - live_bytes;
            taken_count = if script_count <= free_count {
                script_count
            } else {
                missing_count
            };
            (taken_count <= free_count).then_some(live_bytes + taken_count)
        });
    if update_result.is_err() {
        crate::script_memory::release_memory(script_count);
        return None;
    }
    // The script's count gives back what all strings' count didn't take.
    crate::script_memory::release_memory(script_count - taken_count);
    Some(taken_count)
}

/// Gives back the bytes of a freed string. More than two batches spare
/// go back to [`LIVE_TEXT_BYTES`] and the script's count, one batch
/// stays.
#[cfg(not(nphp_runtime))]
#[inline]
fn release_text_bytes(text_length: u64) {
    #[cfg(test)]
    THREAD_TEXT_BYTES.with(|thread_bytes| thread_bytes.set(thread_bytes.get() - text_length));
    let release_spare = |spare_bytes: &SpareBytes| {
        let spare_count = spare_bytes.0.get() + text_length;
        if spare_count > 2 * SPARE_BATCH_SIZE {
            give_back_text_bytes(spare_count - SPARE_BATCH_SIZE);
            spare_bytes.0.set(SPARE_BATCH_SIZE);
        } else {
            spare_bytes.0.set(spare_count);
        }
    };
    if SPARE_TEXT_BYTES.try_with(release_spare).is_err() {
        give_back_text_bytes(text_length);
    }
}

/// Counts `byte_count` more bytes of arrays, as those of strings
/// ([`reserve_text_bytes`]).
#[cfg(not(nphp_runtime))]
#[inline]
pub fn reserve_block_bytes(byte_count: u64) -> bool {
    let is_reserved = reserve_text_bytes(byte_count);
    #[cfg(test)]
    if is_reserved {
        THREAD_TEXT_BYTES.with(|thread_bytes| thread_bytes.set(thread_bytes.get() + byte_count));
    }
    is_reserved
}

/// Gives back the bytes of a freed array.
#[cfg(not(nphp_runtime))]
#[inline]
pub fn release_block_bytes(byte_count: u64) {
    release_text_bytes(byte_count);
}

/// Gives `byte_count` spare bytes back to both counts.
#[cfg(not(nphp_runtime))]
#[cold]
#[inline(never)]
fn give_back_text_bytes(byte_count: u64) {
    LIVE_TEXT_BYTES.fetch_sub(byte_count, Ordering::Relaxed);
    crate::script_memory::release_memory(byte_count);
}

/// Counts `text_length` more bytes of strings, with those of the
/// compiled program's own strings: `false` when all would hold more than
/// [`MAX_TEXT_TOTAL`] bytes.
#[cfg(nphp_runtime)]
#[inline(always)]
fn reserve_text_bytes(text_length: u64) -> bool {
    let heap_state = crate::value_cells::find_heap_state();
    if text_length > MAX_TEXT_TOTAL - heap_state.live_bytes
        || !crate::script_memory::check_memory(text_length)
    {
        return false;
    }
    heap_state.live_bytes += text_length;
    crate::script_memory::update_stack_limit();
    true
}

/// Gives back the bytes of a freed string.
#[cfg(nphp_runtime)]
#[inline(always)]
fn release_text_bytes(text_length: u64) {
    crate::value_cells::find_heap_state().live_bytes -= text_length;
    crate::script_memory::update_stack_limit();
}

/// A string of up to 16 bytes as one number, its first byte the lowest and
/// the bytes after its last one 0: its parts are put together with no
/// memory written, which a read of the whole would have to wait for.
#[derive(Clone, Copy, Default)]
pub struct PackedText {
    packed_bytes: u128,
    text_length: usize,
}

impl PackedText {
    pub const MOST_BYTES: usize = 16;

    /// Adds a string: `false`, with nothing done, when it has no room.
    #[inline(always)]
    pub fn push_text(&mut self, text_value: &TextValue) -> bool {
        text_value.read_first_bytes().is_some_and(|first_bytes| {
            self.push_packed(first_bytes, usize::from(text_value.read_form()))
        })
    }

    /// Adds a whole number of up to eight digits in decimal, with its
    /// sign, as [`PackedText::push_text`]. With no branch for the sign,
    /// which numbers of both signs in turn would have guessed wrong.
    #[inline(always)]
    pub fn push_number(&mut self, whole_number: i64) -> bool {
        let sign_count = usize::from(whole_number < 0);
        // All bits of the sign's byte, or none.
        let sign_byte = u64::from(b'-') & (whole_number >> 63) as u64;
        let (shown_bytes, digit_count) = match u32::try_from(whole_number.unsigned_abs()) {
            // Four digits and a sign: in one register.
            Ok(number_size @ 0..=9999) => {
                let (digit_bytes, digit_count) = pack_short_number(number_size);
                let digit_bytes = u64::from(u32::from_le_bytes(digit_bytes));
                (u128::from(digit_bytes << (8 * sign_count)), digit_count)
            }
            Ok(number_size @ 10_000..=99_999_999) => {
                let (digit_bytes, digit_count) = pack_long_number(number_size);
                (u128::from(digit_bytes) << (8 * sign_count), digit_count)
            }
            _ => return false,
        };
        self.push_packed(
            shown_bytes | u128::from(sign_byte),
            digit_count + sign_count,
        )
    }

    #[inline(always)]
    fn push_packed(&mut self, added_bytes: u128, added_length: usize) -> bool {
        let new_length = self.text_length + added_length;
        if new_length > PackedText::MOST_BYTES {
            return false;
        }
        // Past 15 bytes there is room for none: what is added is 0.
        self.packed_bytes |= added_bytes << ((8 * self.text_length) & 127);
        self.text_length = new_length;
        true
    }

    /// Whether another string is this one: as numbers, with neither put in
    /// memory for the comparison.
    #[inline(always)]
    pub fn is_text(self, other_text: &TextValue) -> bool {
        other_text
            .read_first_bytes()
            .is_some_and(|other_bytes| other_bytes == self.packed_bytes)
            && usize::from(other_text.read_form()) == self.text_length
    }

    /// The bytes, with 0 after the last one, and how many there are.
    #[inline(always)]
    pub fn read_bytes(self) -> ([u8; PackedText::MOST_BYTES], usize) {
        (self.packed_bytes.to_le_bytes(), self.text_length)
    }

    /// Its word as a key a table keeps in itself, when it is a short string
    /// that begins as no whole number does.
    #[inline(always)]
    pub fn find_key_word(self) -> Option<u64> {
        let first_word = self.packed_bytes as u64;
        (self.text_length <= crate::key_texts::MOST_PACKED_KEY && first_word as u8 > b'9')
            .then(|| crate::key_texts::join_key_word(first_word, self.text_length))
    }

    /// The string as one of its own; `None` past a memory limit.
    pub fn create_text(self) -> Option<TextValue> {
        let mut text_value = TextValue::create_filled(self.text_length)?;
        // Safety: a new block, for as many bytes.
        unsafe { text_value.write_packed(self.packed_bytes, self.text_length) };
        Some(text_value)
    }
}

/// A string whose block is the smallest there is, as the last 12 of the
/// block's 16 bytes are: its form and its bytes, with 0 after the last.
#[cfg(not(nphp_runtime))]
#[derive(Clone, Copy)]
pub struct TinyText {
    form_word: u32,
    next_word: u64,
}

#[cfg(not(nphp_runtime))]
impl TinyText {
    /// The text before a number, for [`TinyText::join_number`]: at most
    /// seven bytes, the first the lowest, and their count the highest.
    pub fn pack_text(text_bytes: &[u8]) -> Option<u64> {
        let mut packed_bytes = [0; 8];
        packed_bytes[..7]
            .get_mut(..text_bytes.len())?
            .copy_from_slice(text_bytes);
        packed_bytes[7] = text_bytes.len() as u8;
        Some(u64::from_le_bytes(packed_bytes))
    }

    /// A text as [`TinyText::pack_text`] gives it, then a whole number
    /// below 10,000 in decimal: at most eleven bytes.
    #[inline(always)]
    pub fn join_number(packed_text: u64, short_number: u32) -> TinyText {
        let (digit_bytes, digit_count) = pack_short_number(short_number);
        let digit_bytes = u64::from(u32::from_le_bytes(digit_bytes));
        let text_length = (packed_text >> 56) as usize;
        let text_bytes = packed_text << 8 >> 8;
        let text_bits = 8 * (text_length as u32 & 7);
        // The first eight bytes, then those after them.
        let low_bytes = text_bytes | digit_bytes << text_bits;
        let high_bytes = (digit_bytes >> 1) >> (63 - text_bits);
        TinyText {
            form_word: (text_length + digit_count) as u32 | (low_bytes as u32) << 8,
            next_word: low_bytes >> 24 | high_bytes << 40,
        }
    }

    /// Whether another string is this one.
    #[inline(always)]
    pub fn is_text(self, other_text: &TextValue) -> bool {
        // Safety: a live block has a head. The form of a string says its
        // block's size, and one of the same form is as this one is.
        let text_head = unsafe { other_text.0.as_ref() };
        text_head.form_word == self.form_word && text_head.next_word == self.next_word
    }
}

/// Another string compared with parts one after the other, none of which
/// is written anywhere: `is_same` as far as they were added. Each part
/// gives a new one of these, which stays in the processor's registers.
#[cfg(not(nphp_runtime))]
#[derive(Clone, Copy)]
pub struct ComparedParts<'text> {
    /// The string's bytes; of a short string all its block has for them,
    /// 0 after the last, so that most parts are compared as one number.
    block_bytes: &'text [u8],
    text_length: usize,
    added_length: usize,
    is_same: bool,
}

#[cfg(not(nphp_runtime))]
impl<'text> ComparedParts<'text> {
    #[inline(always)]
    pub fn create_parts(compared_text: &'text TextValue) -> ComparedParts<'text> {
        let text_form = compared_text.read_form();
        let text_length = usize::from(text_form);
        let block_bytes = if text_form == LONG_FORM || text_length <= TINY_TEXT_SIZE {
            compared_text.find_bytes()
        } else {
            // Safety: the block of a short string has that many, each
            // written when it was made.
            unsafe {
                core::slice::from_raw_parts(
                    compared_text.find_block_bytes(INLINE_OFFSET),
                    SHORT_TEXT_SIZE,
                )
            }
        };
        ComparedParts {
            block_bytes,
            text_length: if text_form == LONG_FORM {
                block_bytes.len()
            } else {
                text_length
            },
            added_length: 0,
            is_same: true,
        }
    }

    #[inline(always)]
    pub fn add_text(self, part_text: &TextValue) -> ComparedParts<'text> {
        let part_length = usize::from(part_text.read_form());
        if part_length <= 8 {
            // Safety: a live block has a head.
            let text_head = unsafe { part_text.0.as_ref() };
            return self.add_packed(
                u64::from(text_head.form_word >> 8) | text_head.next_word << 24,
                part_length,
            );
        }
        self.add_bytes(part_text.find_bytes())
    }

    #[inline(always)]
    pub fn add_number(self, whole_number: i64) -> ComparedParts<'text> {
        if let Ok(short_number @ 0..=9999) = u32::try_from(whole_number) {
            let (digit_bytes, digit_count) = pack_short_number(short_number);
            return self.add_packed(u64::from(u32::from_le_bytes(digit_bytes)), digit_count);
        }
        let mut integer_buffer = [0; 20];
        self.add_bytes(format_integer(whole_number, &mut integer_buffer))
    }

    /// Whether the parts added are the whole string.
    #[inline(always)]
    pub fn is_whole(self) -> bool {
        self.is_same && self.added_length == self.text_length
    }

    /// At most eight bytes, the first the lowest and 0 past the last.
    #[inline(always)]
    fn add_packed(self, part_bytes: u64, part_length: usize) -> ComparedParts<'text> {
        if let Some(own_bytes) = self
            .block_bytes
            .get(self.added_length..self.added_length + 8)
            .and_then(|own_bytes| own_bytes.first_chunk::<8>())
        {
            // The bytes of the string that are past the part don't count.
            let part_mask = u64::MAX.unbounded_shr(64 - 8 * part_length as u32);
            return ComparedParts {
                added_length: self.added_length + part_length,
                is_same: self.is_same & (u64::from_le_bytes(*own_bytes) & part_mask == part_bytes),
                ..self
            };
        }
        self.add_bytes(&part_bytes.to_le_bytes()[..part_length.min(8)])
    }

    #[inline(always)]
    fn add_bytes(self, part_bytes: &[u8]) -> ComparedParts<'text> {
        ComparedParts {
            added_length: self.added_length + part_bytes.len(),
            is_same: self.is_same & has_bytes_at(self.block_bytes, self.added_length, part_bytes),
            ..self
        }
    }
}

/// Whether these bytes are at a place of others.
#[cfg(not(nphp_runtime))]
#[inline(never)]
fn has_bytes_at(all_bytes: &[u8], byte_offset: usize, part_bytes: &[u8]) -> bool {
    all_bytes.get(byte_offset..byte_offset + part_bytes.len()) == Some(part_bytes)
}

/// Counts a string whose length changes: `false`, with nothing done, past
/// a limit.
#[inline(always)]
fn change_text_bytes(old_length: usize, new_length: usize) -> bool {
    if new_length <= old_length {
        release_text_bytes((old_length - new_length) as u64);
        return true;
    }
    let added_length = (new_length - old_length) as u64;
    if !reserve_text_bytes(added_length) {
        return false;
    }
    #[cfg(test)]
    THREAD_TEXT_BYTES.with(|thread_bytes| thread_bytes.set(thread_bytes.get() + added_length));
    true
}

/// [`change_text_bytes`] for a short string written over where it is,
/// whose new length is now the old one, now a byte more or less (a name
/// made from a number of a few digits): which, the processor can't
/// guess, so the bytes of the old string go back to the thread's spare
/// ones and those of the new one are taken from them, in one step for
/// all three.
#[cfg(not(nphp_runtime))]
#[inline(always)]
fn change_short_bytes(old_length: usize, new_length: usize) -> bool {
    let change_spare = |spare_bytes: &SpareBytes| {
        // Fewer spare bytes than the new string takes is a number far
        // above two batches: one comparison for both ends.
        let spare_count = (spare_bytes.0.get() + old_length as u64).wrapping_sub(new_length as u64);
        if spare_count > 2 * SPARE_BATCH_SIZE {
            return false;
        }
        spare_bytes.0.set(spare_count);
        true
    };
    if !SPARE_TEXT_BYTES.try_with(change_spare).unwrap_or(false) {
        return new_length == old_length || change_text_bytes(old_length, new_length);
    }
    #[cfg(test)]
    THREAD_TEXT_BYTES.with(|thread_bytes| {
        thread_bytes.set(thread_bytes.get() + new_length as u64 - old_length as u64);
    });
    true
}

/// [`change_text_bytes`], asked only when the length changes.
#[cfg(nphp_runtime)]
#[inline(always)]
fn change_short_bytes(old_length: usize, new_length: usize) -> bool {
    new_length == old_length || change_text_bytes(old_length, new_length)
}

/// Copies a part of a string, most often a few bytes: those with no call,
/// as two copies, of the first bytes and of the last, which may overlap.
#[inline(always)]
fn copy_part_bytes(target_bytes: &mut [u8], part_bytes: &[u8]) {
    /// `true` when both have `N` bytes and at most twice that.
    #[inline(always)]
    fn copy_both_ends<const N: usize>(target_bytes: &mut [u8], part_bytes: &[u8]) -> bool {
        let (Some(&first_bytes), Some(&last_bytes)) =
            (part_bytes.first_chunk::<N>(), part_bytes.last_chunk::<N>())
        else {
            return false;
        };
        if let Some(first_target) = target_bytes.first_chunk_mut::<N>() {
            *first_target = first_bytes;
        }
        if let Some(last_target) = target_bytes.last_chunk_mut::<N>() {
            *last_target = last_bytes;
        }
        true
    }
    if part_bytes.len() > 16 {
        target_bytes.copy_from_slice(part_bytes);
        return;
    }
    let _ = copy_both_ends::<8>(target_bytes, part_bytes)
        || copy_both_ends::<4>(target_bytes, part_bytes)
        || copy_both_ends::<2>(target_bytes, part_bytes)
        || copy_both_ends::<1>(target_bytes, part_bytes);
}

/// Writes all `text_items` one after the other.
#[inline(always)]
fn write_part_bytes(target_bytes: &mut [u8], text_items: &[&[u8]]) {
    let mut written_length = 0;
    for part_bytes in text_items {
        let end_offset = written_length + part_bytes.len();
        copy_part_bytes(&mut target_bytes[written_length..end_offset], part_bytes);
        written_length = end_offset;
    }
}

impl TextValue {
    /// Whether nothing else uses the string.
    #[inline(always)]
    pub fn is_only_user(&self) -> bool {
        self.count_text_uses() == 1
    }

    /// A string of `text_bytes`; `None` when the strings would hold more
    /// than [`MAX_TEXT_TOTAL`] bytes.
    pub fn create_text(text_bytes: Vec<u8>) -> Option<TextValue> {
        TextValue::create_joined(&text_bytes, b"")
    }

    /// A new string of `text_length` bytes that are still to be written;
    /// `None` past a memory limit.
    #[inline(always)]
    fn create_filled(text_length: usize) -> Option<TextValue> {
        if !reserve_text_bytes(text_length as u64) {
            return None;
        }
        #[cfg(test)]
        THREAD_TEXT_BYTES
            .with(|thread_bytes| thread_bytes.set(thread_bytes.get() + text_length as u64));
        Some(TextValue(take_text_block(text_length)))
    }

    /// A string of `text_length` bytes, all of which `write_bytes` writes;
    /// `None` past a memory limit.
    #[inline(always)]
    pub fn create_exact(
        text_length: usize,
        write_bytes: impl FnOnce(&mut [u8]),
    ) -> Option<TextValue> {
        if !reserve_text_bytes(text_length as u64) {
            return None;
        }
        let Some(text_head) = try_text_block(text_length) else {
            release_text_bytes(text_length as u64);
            return None;
        };
        #[cfg(test)]
        THREAD_TEXT_BYTES
            .with(|thread_bytes| thread_bytes.set(thread_bytes.get() + text_length as u64));
        let mut text_value = TextValue(text_head);
        write_bytes(text_value.find_own_bytes()?);
        Some(text_value)
    }

    /// The string `left_bytes` then `right_bytes`, built in place: no
    /// memory is taken for the two parts on their own.
    pub fn create_joined(left_bytes: &[u8], right_bytes: &[u8]) -> Option<TextValue> {
        TextValue::create_from_parts(
            &[left_bytes, right_bytes],
            left_bytes.len() + right_bytes.len(),
        )
    }

    /// A string of `text_length` bytes that `fill_bytes` writes: counted
    /// before its memory is taken, so any length is safe to ask for.
    pub fn create_written(
        text_length: u64,
        fill_bytes: impl FnOnce(&mut [u8]) -> bool,
    ) -> Option<TextValue> {
        if !reserve_text_bytes(text_length) {
            return None;
        }
        let mut text_bytes = Vec::new();
        let is_filled = text_bytes.try_reserve_exact(text_length as usize).is_ok() && {
            text_bytes.resize(text_length as usize, 0);
            fill_bytes(&mut text_bytes)
        };
        release_text_bytes(text_length);
        is_filled.then(|| TextValue::create_text(text_bytes))?
    }

    /// The string of all `text_items`, `joined_length` bytes: built at once.
    pub fn create_from_parts(text_items: &[&[u8]], joined_length: usize) -> Option<TextValue> {
        assert!(joined_length == text_items.iter().map(|part_bytes| part_bytes.len()).sum());
        let mut text_value = TextValue::create_filled(joined_length)?;
        // Safety: a new block, for as many bytes as the parts have.
        unsafe { text_value.write_items(text_items, joined_length) };
        Some(text_value)
    }

    /// Makes a short string, which nothing else uses, the string of all
    /// `text_items`, `new_length` bytes: `false`, with nothing done, for any
    /// other string, for one whose block is of another size and past a
    /// memory limit.
    #[inline(always)]
    pub fn replace_short(&mut self, text_items: &[&[u8]], new_length: usize) -> bool {
        let Some(old_length) = self.find_own_short() else {
            return false;
        };
        if new_length > SHORT_TEXT_SIZE
            || (new_length <= TINY_TEXT_SIZE) != (old_length <= TINY_TEXT_SIZE)
            || !change_short_bytes(old_length, new_length)
        {
            return false;
        }
        // Safety: nothing else uses the block, which is of the size for
        // the new length too; the parts are borrowed apart from it. The
        // bytes a short string doesn't use are 0.
        unsafe {
            self.write_packed(0, new_length);
            self.write_items(text_items, new_length);
        }
        true
    }

    /// Makes a long string, which nothing else uses, the string of all
    /// `text_items`, `joined_length` bytes: `false`, with nothing done, for
    /// any other string, for a short one and past a memory limit. One of
    /// the same length is written over.
    #[inline(always)]
    pub fn replace_long(&mut self, text_items: &[&[u8]], joined_length: usize) -> bool {
        if joined_length <= SHORT_TEXT_SIZE
            || self.read_form() != LONG_FORM
            || self.count_text_uses() != 1
            || !self.resize_long(joined_length, false)
        {
            return false;
        }
        debug_assert!(
            joined_length
                == text_items
                    .iter()
                    .map(|part_bytes| part_bytes.len())
                    .sum::<usize>()
        );
        // Safety: nothing else uses the block, which is one for the new
        // length now; the parts are borrowed apart from it.
        unsafe { self.write_items(text_items, joined_length) };
        true
    }

    /// Makes the block of a long string that nothing else uses one for
    /// `new_length` bytes, more than a short string has, with the bytes it
    /// has when `keeps_bytes`: `false`, with nothing done, past a memory
    /// limit.
    #[inline(always)]
    fn resize_long(&mut self, new_length: usize, keeps_bytes: bool) -> bool {
        let old_length = self.find_bytes().len();
        new_length == old_length || self.move_long(old_length, new_length, keeps_bytes)
    }

    /// [`Self::resize_long`] for another length.
    #[inline(never)]
    fn move_long(&mut self, old_length: usize, new_length: usize, keeps_bytes: bool) -> bool {
        if !change_text_bytes(old_length, new_length) {
            return false;
        }
        let (old_size, new_size) = (find_text_size(old_length), find_text_size(new_length));
        // Safety: the block was taken for the old length, and only this
        // uses it; the new size isn't 0. The head stays, or is written
        // again.
        unsafe {
            let old_block = self.0.as_ptr() as *mut u8;
            let new_block = if keeps_bytes || old_size.max(new_size) <= LARGEST_SMALL_SIZE {
                realloc(old_block, find_text_layout(old_size), new_size)
            } else {
                // The old bytes go first: the two are never held at once.
                dealloc(old_block, find_text_layout(old_size));
                alloc(find_text_layout(new_size))
            };
            let Some(text_head) = NonNull::new(new_block as *mut TextHead) else {
                handle_alloc_error(find_text_layout(new_size));
            };
            text_head.write(TextHead {
                use_count: core::cell::Cell::new(1),
                form_word: u32::from(LONG_FORM),
                next_word: new_length as u64,
            });
            self.0 = text_head;
        }
        true
    }

    /// Whether the string is a short one, kept in its block.
    #[inline(always)]
    pub fn is_short_text(&self) -> bool {
        self.read_form() != LONG_FORM
    }

    /// Whether [`Self::replace_short`] may write over this string: a short
    /// one that nothing else uses.
    #[inline(always)]
    pub fn is_replaceable(&self) -> bool {
        self.find_own_short().is_some()
    }

    /// Makes a short string that nothing else uses the one packed:
    /// `false`, with nothing done, for any other, for one whose block is
    /// of another size and past a memory limit.
    #[inline(always)]
    pub fn replace_packed(&mut self, packed_text: PackedText) -> bool {
        let Some(old_length) = self.find_own_short() else {
            return false;
        };
        let new_length = packed_text.text_length;
        if (new_length <= TINY_TEXT_SIZE) != (old_length <= TINY_TEXT_SIZE)
            || !change_short_bytes(old_length, new_length)
        {
            return false;
        }
        // Safety: nothing else uses the block, which is of the size for
        // the new length too.
        unsafe { self.write_packed(packed_text.packed_bytes, new_length) };
        true
    }

    /// [`TextValue::replace_packed`] of a string of the smallest block.
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub fn replace_tiny(&mut self, tiny_text: TinyText) -> bool {
        let Some(old_length) = self.find_own_short() else {
            return false;
        };
        let new_length = usize::from(tiny_text.form_word as u8);
        if old_length > TINY_TEXT_SIZE || !change_short_bytes(old_length, new_length) {
            return false;
        }
        // Safety: nothing else uses the block, which has a head.
        unsafe {
            let text_head = self.0.as_ptr();
            (*text_head).form_word = tiny_text.form_word;
            (*text_head).next_word = tiny_text.next_word;
        }
        true
    }

    /// Makes a string that nothing else uses the one gathered, when both
    /// have blocks of one size or both are long: `false`, with nothing
    /// done, for any other and past a memory limit.
    #[inline(always)]
    pub fn replace_gathered(&mut self, gathered_text: &GatheredText, new_length: usize) -> bool {
        if new_length > SHORT_TEXT_SIZE {
            return self.replace_long(&[gathered_text.find_bytes(new_length)], new_length);
        }
        let Some(old_length) = self.find_own_short() else {
            return false;
        };
        let is_tiny = new_length <= TINY_TEXT_SIZE;
        if is_tiny != (old_length <= TINY_TEXT_SIZE) || !change_short_bytes(old_length, new_length)
        {
            return false;
        }
        // Safety: nothing else uses the block, which has as many bytes
        // after its form; those gathered past the last one are 0.
        unsafe {
            let inline_bytes = self.find_block_bytes(INLINE_OFFSET);
            *self.find_block_bytes(FORM_OFFSET) = new_length as u8;
            if is_tiny {
                if let Some(tiny_bytes) = gathered_text.text_bytes.first_chunk::<TINY_TEXT_SIZE>() {
                    *inline_bytes.cast::<[u8; TINY_TEXT_SIZE]>() = *tiny_bytes;
                }
            } else if let Some(short_bytes) =
                gathered_text.text_bytes.first_chunk::<SHORT_TEXT_SIZE>()
            {
                *inline_bytes.cast::<[u8; SHORT_TEXT_SIZE]>() = *short_bytes;
            }
        }
        true
    }

    /// Whether the string is a long one: its block has its length.
    #[inline(always)]
    pub fn is_long_text(&self) -> bool {
        self.read_form() == LONG_FORM
    }

    /// Adds `added_bytes` at the end, when nothing else uses the string
    /// and the limits leave room for them: `false`, with the string as it
    /// was, otherwise. A long string's memory is made larger, where it is
    /// when it can be, so a string that grows bit by bit (`.=`) is not
    /// copied each time.
    pub fn append_bytes(&mut self, added_bytes: &[u8]) -> bool {
        if self.count_text_uses() != 1 {
            return false;
        }
        let last_length = self.find_bytes().len();
        let grown_length = last_length + added_bytes.len();
        let is_long = self.is_long_text();
        // A short string whose block has no room is made again.
        if is_long {
            if !self.resize_long(grown_length, true) {
                return false;
            }
        } else if find_text_size(last_length) != find_text_size(grown_length)
            || grown_length > SHORT_TEXT_SIZE
            || !change_text_bytes(last_length, grown_length)
        {
            return false;
        }
        // Safety: nothing else uses the block, which is one for the grown
        // length now, so what is added is not in it.
        unsafe {
            let bytes_offset = if is_long {
                HEAD_SIZE
            } else {
                *self.find_block_bytes(FORM_OFFSET) = grown_length as u8;
                INLINE_OFFSET
            };
            core::ptr::copy_nonoverlapping(
                added_bytes.as_ptr(),
                self.find_block_bytes(bytes_offset + last_length),
                added_bytes.len(),
            );
        }
        true
    }

    #[inline(always)]
    pub fn find_bytes(&self) -> &[u8] {
        let text_form = self.read_form();
        // Safety: a live block has as many bytes at these places as its
        // form, or its length, says.
        unsafe {
            if text_form == LONG_FORM {
                core::slice::from_raw_parts(
                    self.find_block_bytes(HEAD_SIZE),
                    (*self.0.as_ptr()).next_word as usize,
                )
            } else {
                core::slice::from_raw_parts(
                    self.find_block_bytes(INLINE_OFFSET),
                    usize::from(text_form),
                )
            }
        }
    }

    /// The first 16 bytes of a string that is not long as one number, its
    /// first byte the lowest, 0 for those it doesn't have; `None` for a
    /// long one.
    #[inline(always)]
    fn read_first_bytes(&self) -> Option<u128> {
        let text_form = self.read_form();
        if text_form == LONG_FORM {
            return None;
        }
        // Safety: a live block has a head, and one of more bytes than a
        // tiny string's as many bytes again.
        unsafe {
            let text_head = self.0.as_ptr();
            let head_bytes =
                u128::from((*text_head).form_word >> 8) | u128::from((*text_head).next_word) << 24;
            Some(if usize::from(text_form) <= TINY_TEXT_SIZE {
                head_bytes
            } else {
                head_bytes | u128::from(*text_head.add(1).cast::<u64>()) << 88
            })
        }
    }

    /// A string of at most 16 bytes as [`Self::read_first_bytes`] gives
    /// it, and its length: what a table's search for a key reads.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn read_packed(&self) -> Option<(u128, usize)> {
        let text_length = usize::from(self.read_form());
        if text_length > PackedText::MOST_BYTES {
            return None;
        }
        self.read_first_bytes()
            .map(|first_bytes| (first_bytes, text_length))
    }

    /// The first byte of a string of at most 16 bytes, 0 for one with
    /// none, and its length.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn read_key_start(&self) -> Option<(u8, usize)> {
        // Safety: the block is live while this uses it.
        let form_word = unsafe { self.0.as_ref() }.form_word;
        let text_length = usize::from(form_word as u8);
        (text_length <= PackedText::MOST_BYTES).then_some(((form_word >> 8) as u8, text_length))
    }

    /// The form of the string's block with the 7 bytes after it: the
    /// length and the first 7 bytes of a string that is not long, and what
    /// two equal strings always have the same.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn read_start_word(&self) -> u64 {
        // Safety: the block is live while this uses it, and has a head,
        // whose last 12 bytes these are the first 8 of.
        unsafe {
            (self.0.as_ptr() as *const u8)
                .add(FORM_OFFSET)
                .cast::<u64>()
                .read_unaligned()
        }
    }

    /// The word an array has for the string as its key when it is one of
    /// at most 7 bytes ([`crate::key_texts::join_key_word`]); 0 for a
    /// longer one.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn pack_word(&self) -> u64 {
        let text_length = usize::from(self.read_form());
        if text_length > MOST_PACKED_KEY {
            return 0;
        }
        // Safety: the block is live while this uses it.
        let text_head = unsafe { self.0.as_ref() };
        let first_bytes = u64::from(text_head.form_word >> 8) | text_head.next_word << 24;
        // Those past its last one are 0, as in every short string.
        debug_assert!(first_bytes >> (8 * text_length) == 0);
        join_key_word(first_bytes, text_length)
    }

    /// The form and 7 bytes of a short string: the block's from the fifth
    /// on, of its first 16, which are written in every form.
    #[inline(always)]
    pub fn find_form_start(&self) -> *const u64 {
        // Safety: inside the block.
        unsafe {
            (self.0.as_ptr() as *const u8)
                .add(core::mem::offset_of!(TextHead, form_word))
                .cast()
        }
    }

    /// [`Self::pack_word`] of a string that starts with a letter or any
    /// other byte past the digits; `None` for another one. For many
    /// strings one after the other: the form and the bytes are one read of
    /// memory, for which the processor waits when they were just written.
    #[inline(always)]
    pub fn pack_letter_word(&self) -> Option<u64> {
        // Safety: the block is live while this uses it.
        let form_bytes = unsafe { self.find_form_start().read_unaligned() };
        let text_length = form_bytes & 0xFF;
        if text_length > MOST_PACKED_KEY as u64 || (form_bytes >> 8) as u8 <= b'9' {
            return None;
        }
        // The length twice, and one more, in the place of the length.
        let key_word = form_bytes + text_length + 1;
        debug_assert_eq!(key_word, self.pack_word());
        Some(key_word)
    }

    /// The string of an array's key of at most 7 bytes, 0 past the last;
    /// `None` past a memory limit.
    #[allow(dead_code)]
    pub fn create_packed(key_number: u64, key_length: usize) -> Option<TextValue> {
        PackedText {
            packed_bytes: u128::from(key_number),
            text_length: key_length,
        }
        .create_text()
    }

    /// The string of these bytes; `None` past a memory limit.
    #[allow(dead_code)]
    pub fn copy_bytes(text_bytes: &[u8]) -> Option<TextValue> {
        TextValue::create_joined(text_bytes, b"")
    }

    /// Makes a string of one byte, which nothing else uses, the string
    /// `text_byte`: `false`, with nothing done, for any other string.
    #[inline(always)]
    pub fn replace_character(&mut self, text_byte: u8) -> bool {
        if self.find_own_short() != Some(1) {
            return false;
        }
        // Safety: nothing else uses the block, which has that byte.
        unsafe { *self.find_block_bytes(INLINE_OFFSET) = text_byte };
        true
    }

    /// Whether more than one place uses the string's block: a key of an
    /// array written in the script is also its program's.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn is_shared_block(&self) -> bool {
        self.count_text_uses() > 1
    }

    /// Whether both hold the same bytes. Two equal strings are the same
    /// from their form on, so most that differ are told apart by the
    /// first 12 bytes after their count, read as they are written.
    #[inline(always)]
    pub fn is_same_text(&self, other_text: &TextValue) -> bool {
        // Safety: live blocks have a head each, and one of a short string
        // that is not tiny as many bytes again.
        unsafe {
            let (left_head, right_head) = (self.0.as_ptr(), other_text.0.as_ptr());
            if (*left_head).form_word != (*right_head).form_word
                || (*left_head).next_word != (*right_head).next_word
            {
                return false;
            }
            let text_form = self.read_form();
            if usize::from(text_form) <= TINY_TEXT_SIZE {
                return true;
            }
            if text_form != LONG_FORM {
                let [left_word, left_end] = *left_head.add(1).cast::<[u64; 2]>();
                let [right_word, right_end] = *right_head.add(1).cast::<[u64; 2]>();
                return (left_word ^ right_word) | (left_end ^ right_end) == 0;
            }
        }
        self.is_same_block(other_text) || self.find_bytes() == other_text.find_bytes()
    }

    /// `$text[offset] = byte` in a string that has that character (from its
    /// end below 0) and that nothing else uses: `false`, with nothing done,
    /// for any other.
    #[inline(always)]
    pub fn change_byte(&mut self, offset_value: i64, text_byte: u8) -> bool {
        let Some(text_bytes) = self.find_own_bytes() else {
            return false;
        };
        let byte_offset = if offset_value < 0 {
            offset_value.wrapping_add(text_bytes.len() as i64)
        } else {
            offset_value
        };
        match usize::try_from(byte_offset)
            .ok()
            .and_then(|byte_offset| text_bytes.get_mut(byte_offset))
        {
            Some(changed_byte) => {
                *changed_byte = text_byte;
                true
            }
            None => false,
        }
    }

    /// `$text[offset] = byte`: in place when nothing else uses the string,
    /// else in a copy, with spaces up to an offset past the end. `false`,
    /// with the string as it was, past a memory limit.
    pub fn write_byte(&mut self, byte_offset: usize, text_byte: u8) -> bool {
        let text_length = self.find_bytes().len();
        if byte_offset >= text_length {
            const SPACE_BYTES: [u8; 64] = [b' '; 64];
            let space_count = byte_offset - text_length;
            let is_grown = space_count < SPACE_BYTES.len() && {
                let mut added_bytes = SPACE_BYTES;
                added_bytes[space_count] = text_byte;
                self.append_bytes(&added_bytes[..=space_count])
            };
            return is_grown || self.write_past_end(byte_offset, text_byte);
        }
        if self.count_text_uses() != 1 {
            let Some(copied_text) = TextValue::create_joined(self.find_bytes(), b"") else {
                return false;
            };
            *self = copied_text;
        }
        match self.find_own_bytes() {
            Some(text_bytes) => text_bytes[byte_offset] = text_byte,
            None => unreachable!("the copy is this value's alone"),
        }
        true
    }

    /// A copy of the string, with spaces up to `byte_offset` and
    /// `text_byte` there.
    fn write_past_end(&mut self, byte_offset: usize, text_byte: u8) -> bool {
        // Counted, and refused past the limit, before any memory is taken.
        let Some(padded_text) = TextValue::create_filled(byte_offset + 1) else {
            return false;
        };
        let text_bytes = self.find_bytes();
        let bytes_offset = if padded_text.is_long_text() {
            HEAD_SIZE
        } else {
            INLINE_OFFSET
        };
        // Safety: a new block, for `byte_offset` bytes and one more, of
        // which the string has fewer.
        unsafe {
            let padded_bytes = padded_text.find_block_bytes(bytes_offset);
            core::ptr::copy_nonoverlapping(text_bytes.as_ptr(), padded_bytes, text_bytes.len());
            padded_bytes
                .add(text_bytes.len())
                .write_bytes(b' ', byte_offset - text_bytes.len());
            *padded_bytes.add(byte_offset) = text_byte;
        }
        *self = padded_text;
        true
    }

    /// Whether `==` finds the two strings equal, when one look tells it:
    /// the same bytes are equal, and different ones are not when one of
    /// the two starts as no number does. `None` when both may be numbers.
    #[inline(always)]
    pub fn compare_at_once(&self, other_text: &TextValue) -> Option<bool> {
        // Two long strings first: their kind is looked at once, for both
        // questions.
        if self.is_long_text() && other_text.is_long_text() {
            let (left_bytes, right_bytes) = (self.find_bytes(), other_text.find_bytes());
            if left_bytes.len() == right_bytes.len() && left_bytes == right_bytes {
                return Some(true);
            }
            let is_word = crate::value_rules::is_word_text(left_bytes)
                || crate::value_rules::is_word_text(right_bytes);
            return if is_word { Some(false) } else { None };
        }
        if self.is_same_text(other_text) {
            return Some(true);
        }
        if self.is_word_text() || other_text.is_word_text() {
            return Some(false);
        }
        None
    }

    /// The order of two short strings' bytes, when their first 16 tell
    /// it: the bytes a short string doesn't use are 0, below any other.
    #[inline(always)]
    pub fn order_short_text(&self, other_text: &TextValue) -> Option<core::cmp::Ordering> {
        let read_start =
            |text_value: &TextValue| text_value.read_first_bytes().map(u128::swap_bytes);
        match (read_start(self)?, read_start(other_text)?) {
            (left_start, right_start) if left_start == right_start => None,
            (left_start, right_start) => Some(left_start.cmp(&right_start)),
        }
    }

    /// Whether the string is no number for sure, from its first byte
    /// ([`crate::value_rules::is_word_text`]).
    #[inline(always)]
    pub fn is_word_text(&self) -> bool {
        let bytes_offset = if self.is_long_text() {
            HEAD_SIZE
        } else {
            INLINE_OFFSET
        };
        // Safety: every block has a byte there: an empty string's is 0.
        unsafe { *self.find_block_bytes(bytes_offset) > b'9' }
    }

    /// The bytes of the strings this thread holds.
    #[cfg(test)]
    pub fn count_thread_bytes() -> u64 {
        THREAD_TEXT_BYTES.with(Cell::get)
    }
}

/// In a compiled program, code that arrives while it runs may have
/// references in its slots, whose values aren't of this type: the steps of
/// variables that may be one look through them (`shared_steps.rs`, and
/// those that find a variable by its name), and no other step meets one.
#[cfg(nphp_runtime)]
impl ScriptValue {
    #[inline(always)]
    pub fn see_through(&self) -> &ScriptValue {
        self
    }

    #[inline(always)]
    pub fn see_through_mut(&mut self) -> &mut ScriptValue {
        self
    }

    /// Gives the variable, or its reference, a value; `None` past a memory
    /// limit.
    #[inline(always)]
    pub fn write_through(&mut self, new_value: ScriptValue) -> Option<()> {
        if let ScriptValue::SharedValue(shared_value) = self {
            shared_value.replace_value(crate::item_crossing::create_item(new_value)?);
            return Some(());
        }
        self.write_over(new_value);
        Some(())
    }

    /// The value as a copy of its scope has it: a reference only one place
    /// uses is a value like any other. Past a memory limit it stays one.
    #[inline(always)]
    pub fn copy_item(&self) -> ScriptValue {
        if let ScriptValue::SharedValue(shared_value) = self
            && shared_value.is_last()
            && let Some(held_value) = crate::item_crossing::read_item(shared_value.find_value())
        {
            return held_value;
        }
        self.clone()
    }

    /// The value as an array's element: never, in this program.
    #[inline(always)]
    pub fn find_item_mut(&mut self) -> Option<&mut crate::array_items::ItemValue> {
        None
    }

    #[inline(always)]
    pub fn is_reference(&self) -> bool {
        matches!(self, ScriptValue::SharedValue(_))
    }
}

#[cfg(test)]
mod script_value_tests {
    use super::{ScriptValue, TextValue};

    /// A value is 16 bytes, as a compiled program's cell.
    #[test]
    fn fits_sixteen_bytes() {
        assert_eq!(std::mem::size_of::<ScriptValue>(), 16);
    }

    /// Writing a byte changes only the string written to, in place or
    /// past the end, and counts the bytes it adds.
    #[test]
    fn writes_bytes_like_php() {
        for (start_text, byte_offset, written_text) in [
            ("abc", 1, "a-c".to_string()),
            ("", 0, "-".to_string()),
            ("ab", 2, "ab-".to_string()),
            ("ab", 5, "ab   -".to_string()),
            ("ab", 10, format!("ab{}-", " ".repeat(8))),
            ("ab", 11, format!("ab{}-", " ".repeat(9))),
            ("ab", 26, format!("ab{}-", " ".repeat(24))),
            ("ab", 27, format!("ab{}-", " ".repeat(25))),
            ("ab", 500, format!("ab{}-", " ".repeat(498))),
        ] {
            for is_shared in [false, true] {
                let start_bytes = TextValue::count_thread_bytes();
                let mut text_value =
                    TextValue::create_text(start_text.as_bytes().to_vec()).expect("room");
                let other_value = is_shared.then(|| text_value.clone());
                assert!(text_value.write_byte(byte_offset, b'-'));
                assert_eq!(text_value.find_bytes(), written_text.as_bytes());
                if let Some(other_value) = other_value {
                    assert_eq!(other_value.find_bytes(), start_text.as_bytes());
                }
                assert_eq!(
                    TextValue::count_thread_bytes(),
                    start_bytes + written_text.len() as u64
                );
                drop(text_value);
                assert_eq!(TextValue::count_thread_bytes(), start_bytes);
            }
        }
        let mut short_text = TextValue::create_text(b"a".to_vec()).expect("room");
        assert!(short_text.replace_character(b'b'));
        let _other_text = short_text.clone();
        assert!(!short_text.replace_character(b'c'));
        assert!(!short_text.write_byte(crate::native_layout::MAX_TEXT_TOTAL as usize, b'c'));
        assert_eq!(short_text.find_bytes(), b"b");
    }

    /// Short and long strings, joined or not, keep their bytes.
    #[test]
    fn joins_short_and_long_strings() {
        let long_part = "x".repeat(40);
        for (left_text, right_text) in [
            ("", ""),
            ("n", "8"),
            ("0123456789", "0"),
            ("0123456789", "01"),
            ("0123456789", "01234567890123456"),
            ("0123456789", "012345678901234567"),
            (long_part.as_str(), "y"),
            ("", long_part.as_str()),
        ] {
            let joined_value =
                TextValue::create_joined(left_text.as_bytes(), right_text.as_bytes())
                    .expect("room for it");
            assert_eq!(
                joined_value.find_bytes(),
                format!("{left_text}{right_text}").as_bytes()
            );
        }
    }

    /// Parts put one after the other, and those that don't fit left out
    /// with nothing done.
    #[test]
    fn gathers_parts_in_order() {
        let create_text =
            |text: &str| TextValue::create_text(text.as_bytes().to_vec()).expect("room");
        let mut gathered_text = super::GatheredText::default();
        let text_length = gathered_text
            .push_text(0, &create_text("n"))
            .and_then(|length| gathered_text.push_number(length, 7))
            .and_then(|length| gathered_text.push_text(length, &create_text("")))
            .and_then(|length| gathered_text.push_number(length, -12345))
            .and_then(|length| gathered_text.push_text(length, &create_text(&"y".repeat(40))))
            .and_then(|length| gathered_text.push_float(length, 1.5))
            .expect("room");
        assert_eq!(gathered_text.push_float(text_length, f64::NAN), None);
        let expected_text = format!("n7-12345{}1.5", "y".repeat(40));
        assert_eq!(
            gathered_text.find_bytes(text_length),
            expected_text.as_bytes()
        );
        let long_text = create_text(&"z".repeat(90));
        assert_eq!(gathered_text.push_text(text_length, &long_text), None);
        assert_eq!(
            gathered_text.find_bytes(text_length),
            expected_text.as_bytes()
        );
        for whole_number in [i64::MIN, 7] {
            let mut last_length = text_length;
            while let Some(new_length) = gathered_text.push_number(last_length, whole_number) {
                assert!(new_length > last_length, "it never fills");
                last_length = new_length;
            }
            assert!(last_length <= super::GATHERED_TEXT_SIZE);
        }
    }

    /// A number packed into a string is written as PHP writes it, up to
    /// eight digits; a longer one is left out.
    #[test]
    fn packs_numbers_in_decimal() {
        let edge_numbers = (0..9).flat_map(|digit_count| {
            let edge_number = 10i64.pow(digit_count);
            [
                edge_number - 1,
                edge_number,
                edge_number + 1,
                edge_number * 7 / 3,
            ]
        });
        for whole_number in edge_numbers.chain((0..100_000_000).step_by(9_973)) {
            for signed_number in [whole_number, -whole_number] {
                let mut packed_text = super::PackedText::default();
                let is_packed = packed_text.push_number(signed_number);
                assert_eq!(is_packed, whole_number < 100_000_000, "{signed_number}");
                if is_packed {
                    let (text_bytes, text_length) = packed_text.read_bytes();
                    let shown_number = signed_number.to_string();
                    assert_eq!(&text_bytes[..text_length], shown_number.as_bytes());
                }
            }
        }
    }

    /// A string grows in place when nothing else uses it, and its bytes
    /// are counted.
    #[test]
    fn appends_to_unshared_strings() {
        let start_bytes = TextValue::count_thread_bytes();
        // In its block of 16 bytes, then in one of 32: full, each is made
        // again.
        let mut tiny_text = TextValue::create_joined(b"ab", b"").expect("room for it");
        assert!(tiny_text.append_bytes(b"012345678"));
        assert!(!tiny_text.append_bytes(b"x"));
        assert_eq!(tiny_text.find_bytes(), b"ab012345678");
        let mut short_text = TextValue::create_joined(b"ab0123456789", b"").expect("room for it");
        assert!(short_text.append_bytes(b"012345678901234"));
        assert!(!short_text.append_bytes(b"x"));
        assert_eq!(short_text.find_bytes(), b"ab0123456789012345678901234");
        let mut long_text = TextValue::create_joined(&[b'l'; 30], b"").expect("room for it");
        for _ in 0..1000 {
            assert!(long_text.append_bytes(b"more"));
        }
        assert_eq!(long_text.find_bytes().len(), 4030);
        assert!(long_text.find_bytes().ends_with(b"moremore"));
        assert_eq!(
            TextValue::count_thread_bytes(),
            start_bytes + 11 + 27 + 4030
        );
        let shared_text = long_text.clone();
        assert!(!long_text.append_bytes(b"x"));
        drop(shared_text);
        assert!(long_text.append_bytes(b"x"));
        drop((tiny_text, short_text, long_text));
        assert_eq!(TextValue::count_thread_bytes(), start_bytes);
    }

    /// A string's block is 16 bytes up to 11 bytes, 32 up to 27, then its
    /// own bytes and 16.
    #[test]
    fn keeps_short_strings_small() {
        for (text_length, block_size) in [(0, 16), (11, 16), (12, 32), (27, 32), (28, 44)] {
            assert_eq!(super::find_text_size(text_length), block_size);
        }
    }

    /// Writing one string over another gives the new one whatever the two
    /// lengths are, or changes nothing: then the block is one of another
    /// size, or another place uses it. The bytes are counted.
    #[test]
    fn writes_strings_over_others() {
        let start_bytes = TextValue::count_thread_bytes();
        let text_items: Vec<Vec<u8>> = [0, 1, 4, 11, 12, 16, 17, 27, 28, 29, 60, 600, 700]
            .into_iter()
            .map(|text_length| {
                (0..text_length)
                    .map(|index| b'a' + (index % 26) as u8)
                    .collect()
            })
            .collect();
        for old_bytes in &text_items {
            for new_bytes in &text_items {
                let (first_part, last_part) = new_bytes.split_at(new_bytes.len() / 3);
                let has_same_form = |text_length: usize| match text_length {
                    0..=11 => 0,
                    12..=27 => 1,
                    _ => 2,
                };
                let is_same_form = has_same_form(old_bytes.len()) == has_same_form(new_bytes.len());
                let create_old = || TextValue::create_joined(old_bytes, b"").expect("room");
                let check_text = |held_text: &TextValue, is_replaced: bool| {
                    assert_eq!(is_replaced, is_same_form);
                    let kept_bytes = if is_replaced { new_bytes } else { old_bytes };
                    assert_eq!(held_text.find_bytes(), kept_bytes);
                    let same_text = TextValue::create_joined(kept_bytes, b"").expect("room");
                    assert!(held_text.is_same_text(&same_text));
                };
                let mut held_text = create_old();
                let part_items = [first_part, last_part];
                let is_replaced = held_text.replace_short(&part_items, new_bytes.len())
                    || held_text.replace_long(&part_items, new_bytes.len());
                check_text(&held_text, is_replaced);
                let new_text = TextValue::create_joined(new_bytes, b"").expect("room");
                let mut gathered_text = super::GatheredText::default();
                if let Some(new_length) = gathered_text.push_text(0, &new_text) {
                    let mut held_text = create_old();
                    let is_replaced = held_text.replace_gathered(&gathered_text, new_length);
                    check_text(&held_text, is_replaced);
                    let other_text = held_text.clone();
                    assert!(!held_text.replace_gathered(&gathered_text, new_length));
                    assert!(held_text.is_same_text(&other_text));
                }
                let mut packed_text = super::PackedText::default();
                assert_eq!(packed_text.push_text(&new_text), new_bytes.len() <= 16);
                if new_bytes.len() <= 16 {
                    let mut held_text = create_old();
                    let is_replaced = held_text.replace_packed(packed_text);
                    check_text(&held_text, is_replaced);
                    let packed_value = packed_text.create_text().expect("room");
                    assert!(packed_value.is_same_text(&new_text));
                    assert!(packed_text.is_text(&new_text));
                    let old_text = create_old();
                    assert_eq!(
                        packed_text.is_text(&old_text),
                        old_text.find_bytes() == new_bytes
                    );
                }
            }
        }
        assert_eq!(TextValue::count_thread_bytes(), start_bytes);
    }

    /// A string no longer used gives its memory back, also when a
    /// variable changes type; a copy shares the bytes.
    #[test]
    fn frees_unused_strings() {
        let start_bytes = TextValue::count_thread_bytes();
        let mut slot_values = vec![ScriptValue::NoValue; 2];
        for loop_index in 0..10_000 {
            let text_value =
                TextValue::create_text(format!("n{loop_index}").into_bytes()).expect("room for it");
            slot_values[0] = ScriptValue::TextString(text_value);
            slot_values[1] = slot_values[0].clone();
            slot_values[0] = ScriptValue::IntegerNumber(loop_index);
        }
        let ScriptValue::TextString(last_text) = &slot_values[1] else {
            panic!("the copy is a string");
        };
        assert_eq!(last_text.find_bytes(), b"n9999");
        assert_eq!(TextValue::count_thread_bytes(), start_bytes + 5);
        drop(slot_values);
        assert_eq!(TextValue::count_thread_bytes(), start_bytes);
    }

    /// Comparing short strings whole gives what comparing their bytes
    /// gives, zero bytes at their end included.
    #[test]
    fn compares_texts_like_their_bytes() {
        let mut text_items: Vec<Vec<u8>> = vec![Vec::new()];
        for text_length in 1..30 {
            for last_byte in [0, b'a', b'b', 0xFF] {
                let mut text_bytes = vec![b'a'; text_length];
                text_bytes[text_length - 1] = last_byte;
                text_items.push(text_bytes);
            }
        }
        for left_bytes in &text_items {
            for right_bytes in &text_items {
                let left_text = TextValue::create_text(left_bytes.clone()).expect("room for it");
                let right_text = TextValue::create_text(right_bytes.clone()).expect("room for it");
                assert_eq!(
                    left_text.is_same_text(&right_text),
                    left_bytes == right_bytes
                );
                if let Some(text_order) = left_text.order_short_text(&right_text) {
                    assert_eq!(text_order, left_bytes.cmp(right_bytes));
                }
            }
        }
    }

    /// One look tells whether two strings are equal, unless both may be
    /// numbers.
    #[test]
    fn compares_strings_at_once() {
        let create_text =
            |text_bytes: &str| TextValue::create_text(text_bytes.into()).expect("small");
        let long_word = "a string of more than 27 bytes";
        let long_number = "1000000000000000000000000000";
        for (left_bytes, right_bytes, expected_answer) in [
            ("abc", "abc", Some(true)),
            ("abc", "abd", Some(false)),
            ("", "0", None),
            ("10", "1e1", None),
            ("10", "ten", Some(false)),
            (long_word, long_word, Some(true)),
            (long_word, "a string of more than 27 bytez", Some(false)),
            (long_word, "a string", Some(false)),
            (long_number, long_number, Some(true)),
            (long_number, "1000000000000000000000000000.0", None),
            (long_number, "1e27", None),
            (long_number, long_word, Some(false)),
        ] {
            let (left_text, right_text) = (create_text(left_bytes), create_text(right_bytes));
            for (first_text, second_text) in [(&left_text, &right_text), (&right_text, &left_text)]
            {
                assert_eq!(
                    first_text.compare_at_once(second_text),
                    expected_answer,
                    "{left_bytes} and {right_bytes}"
                );
            }
        }
    }
}
