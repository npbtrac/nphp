//! A value in interpreter mode: one type for every value a variable can
//! hold, whose type can change at any time (dev-docs/02-values.md).
//!
//! A string is shared, not copied, when it is assigned: [`TextValue`]
//! counts the places that use it, and frees it when the last one lets
//! go. All strings together may hold [`MAX_TEXT_TOTAL`] bytes, as in a
//! compiled program, so a script that would use more stops with an
//! error instead of running out of memory.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
#[cfg(not(nphp_runtime))]
use core::cell::Cell;
#[cfg(not(nphp_runtime))]
use std::sync::atomic::{AtomicU64, Ordering};

use crate::native_layout::MAX_TEXT_TOTAL;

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
}

/// A string: its bytes, shared by every place that uses it.
#[derive(Debug, Clone)]
pub struct TextValue(Rc<TextBlock>);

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

/// The bytes the live strings of this process hold, with the bytes each
/// thread has taken ahead ([`SPARE_TEXT_BYTES`]). It never goes past
/// [`MAX_TEXT_TOTAL`].
#[cfg(not(nphp_runtime))]
static LIVE_TEXT_BYTES: AtomicU64 = AtomicU64::new(0);

/// How many bytes a thread takes ahead at a time, so most strings are
/// counted without touching [`LIVE_TEXT_BYTES`] (an atomic update costs
/// about as much as the rest of making a short string).
#[cfg(not(nphp_runtime))]
const SPARE_BATCH_SIZE: u64 = 64 * 1024;

#[cfg(not(nphp_runtime))]
thread_local! {
    /// The bytes this thread has counted in [`LIVE_TEXT_BYTES`] but not
    /// used yet. A string is freed on the thread that made it (`Rc` does
    /// not cross threads), so its bytes come back here.
    static SPARE_TEXT_BYTES: SpareBytes = const { SpareBytes(Cell::new(0)) };
}

#[cfg(test)]
thread_local! {
    /// The bytes of the strings this thread holds, for the tests: other
    /// tests' threads change the shared count at any time.
    static THREAD_TEXT_BYTES: Cell<u64> = const { Cell::new(0) };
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

/// Counts `text_length` more bytes of strings: `false` when all strings
/// would hold more than [`MAX_TEXT_TOTAL`] bytes. Bytes another thread has
/// taken ahead (64 KiB at most) count as used.
#[cfg(not(nphp_runtime))]
fn reserve_text_bytes(text_length: u64) -> bool {
    // The script's memory limit (epic 16, story 5), then nphp's own.
    if !crate::script_memory::reserve_memory(text_length) {
        return false;
    }
    if !reserve_shared_bytes(text_length) {
        crate::script_memory::release_memory(text_length);
        return false;
    }
    true
}

/// Counts `text_length` more bytes of strings of this process.
#[cfg(not(nphp_runtime))]
fn reserve_shared_bytes(text_length: u64) -> bool {
    let reserve_spare = |spare_bytes: &SpareBytes| {
        let spare_count = spare_bytes.0.get();
        if text_length <= spare_count {
            spare_bytes.0.set(spare_count - text_length);
            return true;
        }
        let missing_count = text_length - spare_count;
        let mut taken_count = 0;
        let update_result =
            LIVE_TEXT_BYTES.try_update(Ordering::Relaxed, Ordering::Relaxed, |live_bytes| {
                let free_count = MAX_TEXT_TOTAL - live_bytes;
                taken_count = if missing_count + SPARE_BATCH_SIZE <= free_count {
                    missing_count + SPARE_BATCH_SIZE
                } else {
                    missing_count
                };
                (taken_count <= free_count).then_some(live_bytes + taken_count)
            });
        if update_result.is_err() {
            return false;
        }
        spare_bytes.0.set(spare_count + taken_count - text_length);
        true
    };
    SPARE_TEXT_BYTES
        .try_with(reserve_spare)
        .unwrap_or_else(|_| {
            // The thread is ending: count the bytes directly.
            LIVE_TEXT_BYTES
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |live_bytes| {
                    (text_length <= MAX_TEXT_TOTAL - live_bytes).then_some(live_bytes + text_length)
                })
                .is_ok()
        })
}

/// Gives back the bytes of a freed string. More than two batches spare
/// go back to [`LIVE_TEXT_BYTES`], one batch stays.
#[cfg(not(nphp_runtime))]
fn release_text_bytes(text_length: u64) {
    crate::script_memory::release_memory(text_length);
    #[cfg(test)]
    THREAD_TEXT_BYTES.with(|thread_bytes| thread_bytes.set(thread_bytes.get() - text_length));
    let release_spare = |spare_bytes: &SpareBytes| {
        let spare_count = spare_bytes.0.get() + text_length;
        if spare_count > 2 * SPARE_BATCH_SIZE {
            LIVE_TEXT_BYTES.fetch_sub(spare_count - SPARE_BATCH_SIZE, Ordering::Relaxed);
            spare_bytes.0.set(SPARE_BATCH_SIZE);
        } else {
            spare_bytes.0.set(spare_count);
        }
    };
    if SPARE_TEXT_BYTES.try_with(release_spare).is_err() {
        LIVE_TEXT_BYTES.fetch_sub(text_length, Ordering::Relaxed);
    }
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
        Some(TextValue(Rc::new(text_block)))
    }

    pub fn find_bytes(&self) -> &[u8] {
        self.0.find_bytes()
    }

    /// The bytes of the strings this thread holds.
    #[cfg(test)]
    fn count_thread_bytes() -> u64 {
        THREAD_TEXT_BYTES.with(Cell::get)
    }
}

impl TextBlock {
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
}
