//! A value in interpreter mode: one type for every value a variable can
//! hold, whose type can change at any time (dev-docs/02-values.md).
//!
//! A string is shared, not copied, when it is assigned: [`TextValue`]
//! counts the places that use it, and frees it when the last one lets
//! go. All strings together may hold [`MAX_TEXT_TOTAL`] bytes, as in a
//! compiled program, so a script that would use more stops with an
//! error instead of running out of memory.

use std::rc::Rc;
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

#[derive(Debug)]
struct TextBlock {
    text_bytes: Box<[u8]>,
}

/// The bytes the live strings of this process hold.
static LIVE_TEXT_BYTES: AtomicU64 = AtomicU64::new(0);

impl TextValue {
    /// A string of `text_bytes`; `None` when the strings would hold more
    /// than [`MAX_TEXT_TOTAL`] bytes.
    pub fn create_text(text_bytes: Vec<u8>) -> Option<TextValue> {
        let text_length = text_bytes.len() as u64;
        let reserve_result =
            LIVE_TEXT_BYTES.try_update(Ordering::Relaxed, Ordering::Relaxed, |live_bytes| {
                (text_length <= MAX_TEXT_TOTAL - live_bytes).then_some(live_bytes + text_length)
            });
        reserve_result.ok()?;
        Some(TextValue(Rc::new(TextBlock {
            text_bytes: text_bytes.into_boxed_slice(),
        })))
    }

    pub fn find_bytes(&self) -> &[u8] {
        &self.0.text_bytes
    }

    /// The bytes all live strings hold.
    pub fn count_live_bytes() -> u64 {
        LIVE_TEXT_BYTES.load(Ordering::Relaxed)
    }
}

impl Drop for TextBlock {
    fn drop(&mut self) {
        LIVE_TEXT_BYTES.fetch_sub(self.text_bytes.len() as u64, Ordering::Relaxed);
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

    /// A string no longer used gives its memory back, also when a
    /// variable changes type; a copy shares the bytes.
    #[test]
    fn frees_unused_strings() {
        let start_bytes = TextValue::count_live_bytes();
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
        drop(slot_values);
        // Tests run at the same time may hold strings too, but never this
        // test's 10,000.
        assert!(TextValue::count_live_bytes() < start_bytes + 1000);
    }
}
