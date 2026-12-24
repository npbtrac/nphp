//! A value in interpreter mode: one type for every value a variable can
//! hold, whose type can change at any time (dev-docs/02-values.md).
//!
//! A string is shared, not copied, when it is assigned: [`TextValue`]
//! counts the places that use it, and frees it when the last one lets
//! go. All strings together may hold [`MAX_TEXT_TOTAL`] bytes, as in a
//! compiled program, so a script that would use more stops with an
//! error instead of running out of memory.

use alloc::boxed::Box;
use alloc::vec::Vec;
#[cfg(not(nphp_runtime))]
use core::cell::Cell;
#[cfg(not(nphp_runtime))]
use std::sync::atomic::{AtomicU64, Ordering};

use crate::array_blocks::ArrayValue;
use crate::native_layout::MAX_TEXT_TOTAL;
use crate::value_rules::{ValueView, format_float, format_integer, pack_short_number};

/// A variable's or a temporary value's value.
#[derive(Debug, Clone, Default)]
pub enum ScriptValue {
    /// A variable that has not been given a value yet.
    #[default]
    NoValue,
    NullValue,
    BooleanValue(bool),
    IntegerNumber(i64),
    FloatNumber(f64),
    TextString(TextValue),
    /// An array (epic 18), shared as a string is.
    ArrayItems(ArrayValue),
}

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
#[derive(Debug, Clone)]
pub struct TextValue(SharedBlock);

/// A [`TextBlock`] and how many places use it, in one piece of memory
/// of 32 bytes: PHP's own is 32 bytes for a string of up to 7 bytes and
/// 40 for one of up to 15. (It was the library's own shared pointer,
/// which also counts the places that only watch the block, though a
/// string has none: 48 bytes with it, until improvement 18.3.)
struct SharedBlock(core::ptr::NonNull<CountedBlock>);

struct CountedBlock {
    use_count: core::cell::Cell<usize>,
    text_block: TextBlock,
}

const _: () = assert!(core::mem::size_of::<CountedBlock>() == 32);

impl SharedBlock {
    /// A block used by one place.
    #[inline(always)]
    fn create_shared(text_block: TextBlock) -> SharedBlock {
        let counted_block = Box::new(CountedBlock {
            use_count: core::cell::Cell::new(1),
            text_block,
        });
        SharedBlock(core::ptr::NonNull::from(Box::leak(counted_block)))
    }

    /// The block to change, when this is the only place that uses it.
    #[inline(always)]
    fn find_own_block(&mut self) -> Option<&mut TextBlock> {
        if self.count_block_uses() != 1 {
            return None;
        }
        // Safety: the block is live while this uses it, and nothing else
        // does: no other place can read it while it is changed.
        Some(unsafe { &mut (*self.0.as_ptr()).text_block })
    }

    /// How many places use the block.
    #[inline(always)]
    fn count_block_uses(&self) -> usize {
        // Safety: the block is live while this uses it.
        unsafe { self.0.as_ref() }.use_count.get()
    }

    /// Whether both are one block in memory.
    #[inline(always)]
    fn is_shared_with(&self, other_block: &SharedBlock) -> bool {
        self.0 == other_block.0
    }

    /// Frees the block its last use let go of. A function of its own:
    /// in the code of every place that lets go of a value, it made the
    /// interpreter's loops longer and slower.
    ///
    /// # Safety
    /// Nothing uses the block, which is freed once.
    #[inline(never)]
    unsafe fn free_counted_block(counted_block: core::ptr::NonNull<CountedBlock>) {
        // Safety: the caller's promise; the block was made in a box.
        drop(unsafe { Box::from_raw(counted_block.as_ptr()) });
    }
}

impl core::ops::Deref for SharedBlock {
    type Target = TextBlock;

    #[inline(always)]
    fn deref(&self) -> &TextBlock {
        // Safety: the block is live while this uses it.
        unsafe { &self.0.as_ref().text_block }
    }
}

impl Clone for SharedBlock {
    #[inline(always)]
    fn clone(&self) -> SharedBlock {
        // Safety: the block is live while this uses it.
        let use_count = unsafe { &self.0.as_ref().use_count };
        // Each use is 8 bytes of memory at least, so the count of them
        // can't pass what 8 bytes hold.
        use_count.set(use_count.get() + 1);
        SharedBlock(self.0)
    }
}

impl Drop for SharedBlock {
    #[inline(always)]
    fn drop(&mut self) {
        // Safety: the block is live while this uses it; the last use
        // frees it.
        unsafe {
            let use_count = &self.0.as_ref().use_count;
            let left_count = use_count.get() - 1;
            use_count.set(left_count);
            if left_count == 0 {
                SharedBlock::free_counted_block(self.0);
            }
        }
    }
}

impl core::fmt::Debug for SharedBlock {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        (**self).fmt(formatter)
    }
}

/// The bytes of a string: a short one inside the same memory as its
/// count of users (one allocation), a longer one in memory of its own.
#[derive(Debug)]
enum TextBlock {
    ShortText {
        text_length: u8,
        inline_bytes: [u8; SHORT_TEXT_SIZE],
    },
    LongText(Box<[u8]>),
}

/// The most bytes a string holds inside its count's memory: 22 keeps a
/// block at 24 bytes, as large as a long one's.
const SHORT_TEXT_SIZE: usize = 22;

/// How many bytes [`GatheredText`] has room for.
const GATHERED_TEXT_SIZE: usize = 128;

/// The parts of a string put one after the other before it is written:
/// each is copied whole, with no test of how long it is, and the bytes
/// past the last one are 0.
pub struct GatheredText {
    text_length: usize,
    text_bytes: [u8; GATHERED_TEXT_SIZE],
}

impl Default for GatheredText {
    #[inline(always)]
    fn default() -> GatheredText {
        GatheredText {
            text_length: 0,
            text_bytes: [0; GATHERED_TEXT_SIZE],
        }
    }
}

impl GatheredText {
    /// Adds a string: `false`, with nothing done, when it has no room.
    #[inline(always)]
    pub fn push_text(&mut self, text_value: &TextValue) -> bool {
        let Some(free_bytes) = self.text_bytes.get_mut(self.text_length..) else {
            return false;
        };
        match &*text_value.0 {
            // All its bytes: those it doesn't use are 0.
            TextBlock::ShortText {
                text_length,
                inline_bytes,
            } => {
                let Some(part_target) = free_bytes.first_chunk_mut::<SHORT_TEXT_SIZE>() else {
                    return false;
                };
                *part_target = *inline_bytes;
                self.text_length += usize::from(*text_length);
            }
            TextBlock::LongText(part_bytes) => {
                let Some(part_target) = free_bytes.get_mut(..part_bytes.len()) else {
                    return false;
                };
                part_target.copy_from_slice(part_bytes);
                self.text_length += part_bytes.len();
            }
        }
        true
    }

    /// Adds a whole number in decimal, as [`GatheredText::push_text`].
    #[inline(always)]
    pub fn push_number(&mut self, whole_number: i64) -> bool {
        let Some(part_target) = self
            .text_bytes
            .get_mut(self.text_length..)
            .and_then(|free_bytes| free_bytes.first_chunk_mut::<20>())
        else {
            return false;
        };
        if let Ok(group_number @ 0..=9999) = u32::try_from(whole_number) {
            let (digit_bytes, digit_count) = pack_short_number(group_number);
            if let Some(digit_target) = part_target.first_chunk_mut::<4>() {
                *digit_target = digit_bytes;
            }
            self.text_length += digit_count;
        } else {
            let mut integer_buffer = [0; 20];
            let digit_bytes = format_integer(whole_number, &mut integer_buffer);
            part_target[..digit_bytes.len()].copy_from_slice(digit_bytes);
            self.text_length += digit_bytes.len();
        }
        true
    }

    /// Adds a float as PHP writes it, as [`GatheredText::push_text`]; NAN,
    /// which warns, is not added.
    #[inline(always)]
    pub fn push_float(&mut self, float_number: f64) -> bool {
        let Some(part_target) = self
            .text_bytes
            .get_mut(self.text_length..)
            .and_then(|free_bytes| free_bytes.first_chunk_mut::<32>())
        else {
            return false;
        };
        let mut float_buffer = [0; 32];
        let Ok(float_bytes) = format_float(float_number, &mut float_buffer) else {
            return false;
        };
        part_target[..float_bytes.len()].copy_from_slice(float_bytes);
        self.text_length += float_bytes.len();
        true
    }

    #[inline(always)]
    pub fn find_bytes(&self) -> &[u8] {
        &self.text_bytes[..self.text_length.min(GATHERED_TEXT_SIZE)]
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
    const MOST_BYTES: usize = 16;

    /// Adds a string: `false`, with nothing done, when it has no room.
    #[inline(always)]
    pub fn push_text(&mut self, text_value: &TextValue) -> bool {
        let TextBlock::ShortText {
            text_length,
            inline_bytes,
        } = &*text_value.0
        else {
            return false;
        };
        let Some(first_bytes) = inline_bytes.first_chunk::<{ PackedText::MOST_BYTES }>() else {
            return false;
        };
        self.push_packed(u128::from_le_bytes(*first_bytes), usize::from(*text_length))
    }

    /// Adds a whole number of up to four digits in decimal, with its sign,
    /// as [`PackedText::push_text`]. With no branch for the sign, which
    /// numbers of both signs in turn would have guessed wrong.
    #[inline(always)]
    pub fn push_number(&mut self, whole_number: i64) -> bool {
        let Ok(number_size @ 0..=9999) = u32::try_from(whole_number.unsigned_abs()) else {
            return false;
        };
        let (digit_bytes, digit_count) = pack_short_number(number_size);
        let sign_count = usize::from(whole_number < 0);
        let sign_byte = u64::from(b'-') * sign_count as u64;
        let shown_bytes = u64::from(u32::from_le_bytes(digit_bytes)) << (8 * sign_count);
        self.push_packed(
            u128::from(shown_bytes | sign_byte),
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

    /// The bytes, with 0 after the last one, and how many there are.
    #[inline(always)]
    pub fn read_bytes(self) -> ([u8; PackedText::MOST_BYTES], usize) {
        (self.packed_bytes.to_le_bytes(), self.text_length)
    }

    /// The string as one of its own; `None` past a memory limit.
    pub fn create_text(self) -> Option<TextValue> {
        let text_bytes = self.packed_bytes.to_le_bytes();
        TextValue::create_joined(text_bytes.get(..self.text_length)?, b"")
    }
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
    /// A string of `text_bytes`; `None` when the strings would hold more
    /// than [`MAX_TEXT_TOTAL`] bytes.
    pub fn create_text(text_bytes: Vec<u8>) -> Option<TextValue> {
        TextValue::create_joined(&text_bytes, b"")
    }

    /// The string `left_bytes` then `right_bytes`, built in place: no
    /// memory is taken for the two parts on their own.
    pub fn create_joined(left_bytes: &[u8], right_bytes: &[u8]) -> Option<TextValue> {
        let joined_length = left_bytes.len() + right_bytes.len();
        let text_length = joined_length as u64;
        if !reserve_text_bytes(text_length) {
            return None;
        }
        #[cfg(test)]
        THREAD_TEXT_BYTES.with(|thread_bytes| thread_bytes.set(thread_bytes.get() + text_length));
        let text_block = if joined_length <= SHORT_TEXT_SIZE {
            let mut inline_bytes = [0; SHORT_TEXT_SIZE];
            inline_bytes[..left_bytes.len()].copy_from_slice(left_bytes);
            inline_bytes[left_bytes.len()..joined_length].copy_from_slice(right_bytes);
            TextBlock::ShortText {
                text_length: joined_length as u8,
                inline_bytes,
            }
        } else {
            let mut joined_bytes = Vec::with_capacity(joined_length);
            joined_bytes.extend_from_slice(left_bytes);
            joined_bytes.extend_from_slice(right_bytes);
            TextBlock::LongText(joined_bytes.into_boxed_slice())
        };
        Some(TextValue(SharedBlock::create_shared(text_block)))
    }

    /// The string of all `text_items`, `joined_length` bytes: built at once.
    pub fn create_from_parts(text_items: &[&[u8]], joined_length: usize) -> Option<TextValue> {
        let text_length = joined_length as u64;
        if !reserve_text_bytes(text_length) {
            return None;
        }
        #[cfg(test)]
        THREAD_TEXT_BYTES.with(|thread_bytes| thread_bytes.set(thread_bytes.get() + text_length));
        let text_block = if joined_length <= SHORT_TEXT_SIZE {
            let mut inline_bytes = [0; SHORT_TEXT_SIZE];
            write_part_bytes(&mut inline_bytes, text_items);
            TextBlock::ShortText {
                text_length: joined_length as u8,
                inline_bytes,
            }
        } else {
            let mut joined_bytes = Vec::with_capacity(joined_length);
            for text_bytes in text_items {
                joined_bytes.extend_from_slice(text_bytes);
            }
            TextBlock::LongText(joined_bytes.into_boxed_slice())
        };
        Some(TextValue(SharedBlock::create_shared(text_block)))
    }

    /// Makes a short string, which nothing else uses, the string of all
    /// `text_items`, `new_length` bytes: `false`, with nothing done, for any
    /// other string, for a long one and past a memory limit.
    #[inline(always)]
    pub fn replace_short(&mut self, text_items: &[&[u8]], new_length: usize) -> bool {
        if new_length > SHORT_TEXT_SIZE {
            return false;
        }
        let Some(TextBlock::ShortText {
            text_length,
            inline_bytes,
        }) = self.0.find_own_block()
        else {
            return false;
        };
        if !change_short_bytes(usize::from(*text_length), new_length) {
            return false;
        }
        // The bytes a short string doesn't use are 0.
        *inline_bytes = [0; SHORT_TEXT_SIZE];
        write_part_bytes(inline_bytes, text_items);
        *text_length = new_length as u8;
        true
    }

    /// Makes a long string, which nothing else uses, the string of all
    /// `text_items`, `joined_length` bytes: `false`, with nothing done, for
    /// any other string, for a short one and past a memory limit. One of the same length is
    /// written over.
    #[inline(always)]
    pub fn replace_long(&mut self, text_items: &[&[u8]], joined_length: usize) -> bool {
        if joined_length <= SHORT_TEXT_SIZE {
            return false;
        }
        let Some(TextBlock::LongText(text_bytes)) = self.0.find_own_block() else {
            return false;
        };
        let old_length = text_bytes.len();
        if joined_length == old_length {
            write_part_bytes(text_bytes, text_items);
            return true;
        }
        if !reserve_text_bytes(joined_length as u64) {
            return false;
        }
        #[cfg(test)]
        THREAD_TEXT_BYTES
            .with(|thread_bytes| thread_bytes.set(thread_bytes.get() + joined_length as u64));
        // The old bytes go first: the two are never held at once.
        *text_bytes = Box::default();
        release_text_bytes(old_length as u64);
        let mut joined_bytes = Vec::with_capacity(joined_length);
        for part_bytes in text_items {
            joined_bytes.extend_from_slice(part_bytes);
        }
        *text_bytes = joined_bytes.into_boxed_slice();
        true
    }

    /// Whether the string is a short one, kept in its block.
    #[inline(always)]
    pub fn is_short_text(&self) -> bool {
        matches!(*self.0, TextBlock::ShortText { .. })
    }

    /// Whether [`Self::replace_short`] may write over this string: a short
    /// one that nothing else uses.
    #[inline(always)]
    pub fn is_replaceable(&self) -> bool {
        self.0.count_block_uses() == 1 && matches!(*self.0, TextBlock::ShortText { .. })
    }

    /// Makes a short string that nothing else uses the one packed:
    /// `false`, with nothing done, for any other and past a memory limit.
    #[inline(always)]
    pub fn replace_packed(&mut self, packed_text: PackedText) -> bool {
        let Some(TextBlock::ShortText {
            text_length,
            inline_bytes,
        }) = self.0.find_own_block()
        else {
            return false;
        };
        let (old_length, new_length) = (usize::from(*text_length), packed_text.text_length);
        if !change_short_bytes(old_length, new_length) {
            return false;
        }
        if let Some((first_bytes, last_bytes)) =
            inline_bytes.split_first_chunk_mut::<{ PackedText::MOST_BYTES }>()
        {
            *first_bytes = packed_text.packed_bytes.to_le_bytes();
            if let Some(last_bytes) = last_bytes.first_chunk_mut::<6>() {
                *last_bytes = [0; 6];
            }
        }
        *text_length = new_length as u8;
        true
    }

    /// Makes a string that nothing else uses the one gathered, when both
    /// are short or both are long: `false`, with nothing done, for any
    /// other and past a memory limit.
    #[inline(always)]
    pub fn replace_gathered(&mut self, gathered_text: &GatheredText) -> bool {
        let new_length = gathered_text.text_length;
        match self.0.find_own_block() {
            Some(TextBlock::ShortText {
                text_length,
                inline_bytes,
            }) if new_length <= SHORT_TEXT_SIZE => {
                let old_length = usize::from(*text_length);
                if !change_short_bytes(old_length, new_length) {
                    return false;
                }
                if let Some(short_bytes) = gathered_text.text_bytes.first_chunk::<SHORT_TEXT_SIZE>()
                {
                    *inline_bytes = *short_bytes;
                }
                *text_length = new_length as u8;
                true
            }
            Some(TextBlock::LongText(text_bytes)) if new_length > SHORT_TEXT_SIZE => {
                let new_bytes = gathered_text.find_bytes();
                if text_bytes.len() == new_length {
                    text_bytes.copy_from_slice(new_bytes);
                    return true;
                }
                if !change_text_bytes(text_bytes.len(), new_length) {
                    return false;
                }
                *text_bytes = Box::from(new_bytes);
                true
            }
            _ => false,
        }
    }

    /// Whether the string has memory of its own beside its count's.
    #[inline(always)]
    pub fn is_long_text(&self) -> bool {
        matches!(*self.0, TextBlock::LongText(_))
    }

    /// Adds `added_bytes` at the end, when nothing else uses the string
    /// and the limits leave room for them: `false`, with the string as it
    /// was, otherwise. A long string's memory is made larger, where it is
    /// when it can be, so a string that grows bit by bit (`.=`) is not
    /// copied each time.
    pub fn append_bytes(&mut self, added_bytes: &[u8]) -> bool {
        let Some(text_block) = self.0.find_own_block() else {
            return false;
        };
        let last_length = text_block.find_bytes().len();
        let grown_length = last_length + added_bytes.len();
        // A short string that becomes a long one is made again.
        if matches!(text_block, TextBlock::ShortText { .. }) && grown_length > SHORT_TEXT_SIZE
            || !reserve_text_bytes(added_bytes.len() as u64)
        {
            return false;
        }
        #[cfg(test)]
        THREAD_TEXT_BYTES.with(|thread_bytes| {
            thread_bytes.set(thread_bytes.get() + added_bytes.len() as u64);
        });
        match text_block {
            TextBlock::ShortText {
                text_length,
                inline_bytes,
            } => {
                inline_bytes[last_length..grown_length].copy_from_slice(added_bytes);
                *text_length = grown_length as u8;
            }
            TextBlock::LongText(text_bytes) => {
                let mut grown_bytes = core::mem::take(text_bytes).into_vec();
                grown_bytes.reserve_exact(added_bytes.len());
                grown_bytes.extend_from_slice(added_bytes);
                *text_bytes = grown_bytes.into_boxed_slice();
            }
        }
        true
    }

    #[inline]
    pub fn find_bytes(&self) -> &[u8] {
        self.0.find_bytes()
    }

    /// Makes a string of one byte, which nothing else uses, the string
    /// `text_byte`: `false`, with nothing done, for any other string.
    #[inline(always)]
    pub fn replace_character(&mut self, text_byte: u8) -> bool {
        match self.0.find_own_block() {
            Some(TextBlock::ShortText {
                text_length: 1,
                inline_bytes,
            }) => {
                inline_bytes[0] = text_byte;
                true
            }
            _ => false,
        }
    }

    /// Whether both are the same string in memory, so that copying one
    /// over the other changes nothing.
    #[inline(always)]
    pub fn is_same_block(&self, other_text: &TextValue) -> bool {
        self.0.is_shared_with(&other_text.0)
    }

    /// Whether both hold the same bytes. Two short strings are compared
    /// whole, with their count, at once: the bytes a short one doesn't
    /// use are 0.
    #[inline(always)]
    pub fn is_same_text(&self, other_text: &TextValue) -> bool {
        match (&*self.0, &*other_text.0) {
            (
                TextBlock::ShortText {
                    text_length: left_length,
                    inline_bytes: left_bytes,
                },
                TextBlock::ShortText {
                    text_length: right_length,
                    inline_bytes: right_bytes,
                },
            ) => {
                // Eight bytes at a time; the last two reads overlap. Written
                // out, with one test at the end: a loop over the three
                // places became a call of 60 instructions.
                let read_start = |inline_bytes: &[u8; SHORT_TEXT_SIZE]| {
                    inline_bytes
                        .first_chunk::<16>()
                        .map(|start_bytes| u128::from_ne_bytes(*start_bytes))
                };
                let read_end = |inline_bytes: &[u8; SHORT_TEXT_SIZE]| {
                    inline_bytes
                        .last_chunk::<8>()
                        .map(|end_bytes| u64::from_ne_bytes(*end_bytes))
                };
                left_length == right_length
                    && read_start(left_bytes) == read_start(right_bytes)
                    && read_end(left_bytes) == read_end(right_bytes)
            }
            (TextBlock::LongText(left_bytes), TextBlock::LongText(right_bytes)) => {
                left_bytes.len() == right_bytes.len()
                    && (self.0.is_shared_with(&other_text.0) || left_bytes == right_bytes)
            }
            // A short string and a long one: never as many bytes.
            _ => false,
        }
    }

    /// [`Self::is_same_text`] in the loop of numbers, where the strings
    /// are most often just written ([`Self::replace_packed`]). Apart from
    /// it, for it costs the interpreter's loop a register that every step
    /// uses.
    #[inline(always)]
    pub fn is_same_packed(&self, other_text: &TextValue) -> bool {
        let (
            TextBlock::ShortText {
                text_length: left_length,
                inline_bytes: left_bytes,
            },
            TextBlock::ShortText {
                text_length: right_length,
                inline_bytes: right_bytes,
            },
        ) = (&*self.0, &*other_text.0)
        else {
            return self.is_same_text(other_text);
        };
        // The first 16 bytes, then the others, as they are written: a read
        // across two writes waits for both.
        let read_start = |inline_bytes: &[u8; SHORT_TEXT_SIZE]| {
            inline_bytes
                .first_chunk::<16>()
                .map(|start_bytes| u128::from_ne_bytes(*start_bytes))
        };
        let read_end = |inline_bytes: &[u8; SHORT_TEXT_SIZE]| {
            inline_bytes
                .last_chunk::<6>()
                .and_then(|end_bytes| end_bytes.split_first_chunk::<4>())
                .map(|(four_bytes, two_bytes)| {
                    (
                        u32::from_ne_bytes(*four_bytes),
                        two_bytes
                            .first_chunk::<2>()
                            .map(|two_bytes| u16::from_ne_bytes(*two_bytes)),
                    )
                })
        };
        left_length == right_length
            && read_start(left_bytes) == read_start(right_bytes)
            && read_end(left_bytes) == read_end(right_bytes)
    }

    /// `$text[offset] = byte` in a string that has that character (from its
    /// end below 0) and that nothing else uses: `false`, with nothing done,
    /// for any other.
    #[inline(always)]
    pub fn change_byte(&mut self, offset_value: i64, text_byte: u8) -> bool {
        let text_bytes = match self.0.find_own_block() {
            Some(TextBlock::ShortText {
                text_length,
                inline_bytes,
            }) => &mut inline_bytes[..usize::from(*text_length)],
            Some(TextBlock::LongText(text_bytes)) => &mut text_bytes[..],
            None => return false,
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
        if self.0.find_own_block().is_none() {
            let Some(copied_text) = TextValue::create_joined(self.find_bytes(), b"") else {
                return false;
            };
            *self = copied_text;
        }
        match self.0.find_own_block() {
            Some(TextBlock::ShortText { inline_bytes, .. }) => {
                inline_bytes[byte_offset] = text_byte
            }
            Some(TextBlock::LongText(text_bytes)) => text_bytes[byte_offset] = text_byte,
            None => unreachable!("the copy is this value's alone"),
        }
        true
    }

    /// A copy of the string, with spaces up to `byte_offset` and
    /// `text_byte` there.
    fn write_past_end(&mut self, byte_offset: usize, text_byte: u8) -> bool {
        let padded_length = byte_offset as u64 + 1;
        // Counted, and refused past the limit, before any memory is taken.
        if !reserve_text_bytes(padded_length) {
            return false;
        }
        #[cfg(test)]
        THREAD_TEXT_BYTES.with(|thread_bytes| thread_bytes.set(thread_bytes.get() + padded_length));
        let text_length = self.find_bytes().len();
        let text_block = if byte_offset < SHORT_TEXT_SIZE {
            // The bytes a short string doesn't use are 0.
            let mut inline_bytes = [0; SHORT_TEXT_SIZE];
            inline_bytes[..text_length].copy_from_slice(self.find_bytes());
            inline_bytes[text_length..byte_offset].fill(b' ');
            inline_bytes[byte_offset] = text_byte;
            TextBlock::ShortText {
                text_length: padded_length as u8,
                inline_bytes,
            }
        } else {
            let mut padded_bytes = Vec::with_capacity(byte_offset + 1);
            padded_bytes.extend_from_slice(self.find_bytes());
            padded_bytes.resize(byte_offset, b' ');
            padded_bytes.push(text_byte);
            TextBlock::LongText(padded_bytes.into_boxed_slice())
        };
        *self = TextValue(SharedBlock::create_shared(text_block));
        true
    }

    /// Whether `==` finds the two strings equal, when one look tells it:
    /// the same bytes are equal, and different ones are not when one of
    /// the two starts as no number does. `None` when both may be numbers.
    #[inline(always)]
    pub fn compare_at_once(&self, other_text: &TextValue) -> Option<bool> {
        // Two long strings first: their kind is looked at once, for both
        // questions.
        if let (TextBlock::LongText(left_bytes), TextBlock::LongText(right_bytes)) =
            (&*self.0, &*other_text.0)
        {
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
        let read_start = |text_value: &TextValue| match &*text_value.0 {
            TextBlock::ShortText { inline_bytes, .. } => inline_bytes
                .first_chunk::<16>()
                .map(|start_bytes| u128::from_be_bytes(*start_bytes)),
            TextBlock::LongText(_) => None,
        };
        match (read_start(self)?, read_start(other_text)?) {
            (left_start, right_start) if left_start == right_start => None,
            (left_start, right_start) => Some(left_start.cmp(&right_start)),
        }
    }

    /// Whether the string is no number for sure, from its first byte
    /// ([`crate::value_rules::is_word_text`]).
    #[inline(always)]
    pub fn is_word_text(&self) -> bool {
        match &*self.0 {
            TextBlock::ShortText { inline_bytes, .. } => inline_bytes[0] > b'9',
            TextBlock::LongText(text_bytes) => crate::value_rules::is_word_text(text_bytes),
        }
    }

    /// The bytes of the strings this thread holds.
    #[cfg(test)]
    pub fn count_thread_bytes() -> u64 {
        THREAD_TEXT_BYTES.with(Cell::get)
    }
}

impl TextBlock {
    #[inline]
    fn find_bytes(&self) -> &[u8] {
        match self {
            TextBlock::ShortText {
                text_length,
                inline_bytes,
            } => &inline_bytes[..usize::from(*text_length)],
            TextBlock::LongText(text_bytes) => text_bytes,
        }
    }
}

impl Drop for TextBlock {
    fn drop(&mut self) {
        release_text_bytes(self.find_bytes().len() as u64);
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
            ("ab", 21, format!("ab{}-", " ".repeat(19))),
            ("ab", 22, format!("ab{}-", " ".repeat(20))),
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
            ("0123456789", "012345678901"),
            ("0123456789", "0123456789012"),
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
        assert!(gathered_text.push_text(&create_text("n")));
        assert!(gathered_text.push_number(7));
        assert!(gathered_text.push_text(&create_text("")));
        assert!(gathered_text.push_number(-12345));
        assert!(gathered_text.push_text(&create_text(&"y".repeat(40))));
        assert!(gathered_text.push_float(1.5));
        assert!(!gathered_text.push_float(f64::NAN));
        let expected_text = format!("n7-12345{}1.5", "y".repeat(40));
        assert_eq!(gathered_text.find_bytes(), expected_text.as_bytes());
        assert!(!gathered_text.push_text(&create_text(&"z".repeat(90))));
        assert_eq!(gathered_text.find_bytes(), expected_text.as_bytes());
        let mut turn_count = 0;
        while gathered_text.push_number(i64::MIN) {
            turn_count += 1;
            assert!(turn_count < 10, "it never fills");
        }
        assert!(gathered_text.find_bytes().len() <= super::GATHERED_TEXT_SIZE);
    }

    /// A string grows in place when nothing else uses it, and its bytes
    /// are counted.
    #[test]
    fn appends_to_unshared_strings() {
        let start_bytes = TextValue::count_thread_bytes();
        let mut short_text = TextValue::create_joined(b"ab", b"").expect("room for it");
        assert!(short_text.append_bytes(b"01234567890123456789"));
        assert!(!short_text.append_bytes(b"x"));
        assert_eq!(short_text.find_bytes(), b"ab01234567890123456789");
        let mut long_text = TextValue::create_joined(&[b'l'; 30], b"").expect("room for it");
        for _ in 0..1000 {
            assert!(long_text.append_bytes(b"more"));
        }
        assert_eq!(long_text.find_bytes().len(), 4030);
        assert!(long_text.find_bytes().ends_with(b"moremore"));
        assert_eq!(TextValue::count_thread_bytes(), start_bytes + 22 + 4030);
        let shared_text = long_text.clone();
        assert!(!long_text.append_bytes(b"x"));
        drop(shared_text);
        assert!(long_text.append_bytes(b"x"));
        drop((short_text, long_text));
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
        let long_word = "a string of more than 22 bytes";
        let long_number = "100000000000000000000000000";
        for (left_bytes, right_bytes, expected_answer) in [
            ("abc", "abc", Some(true)),
            ("abc", "abd", Some(false)),
            ("", "0", None),
            ("10", "1e1", None),
            ("10", "ten", Some(false)),
            (long_word, long_word, Some(true)),
            (long_word, "a string of more than 22 bytez", Some(false)),
            (long_word, "a string", Some(false)),
            (long_number, long_number, Some(true)),
            (long_number, "100000000000000000000000000.0", None),
            (long_number, "1e26", None),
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
