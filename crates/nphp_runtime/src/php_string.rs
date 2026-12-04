//! PHP strings: byte strings, not UTF-8.
//!
//! A PHP string can hold any bytes (binary data, Latin-1, broken UTF-8),
//! and every string function works on bytes. So nphp never uses Rust's
//! `String` for PHP values. A [`PhpString`] is shared by reference
//! counting: copying one is cheap, and its bytes are copied only when a
//! shared string is changed (copy-on-write).

use std::fmt;
use std::rc::Rc;

/// A PHP string: an immutable-looking, cheaply cloned byte string.
#[derive(Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PhpString {
    byte_buffer: Rc<Vec<u8>>,
}

impl PhpString {
    pub fn create_empty() -> Self {
        Self::default()
    }

    pub fn get_byte_slice(&self) -> &[u8] {
        &self.byte_buffer
    }

    pub fn get_length(&self) -> usize {
        self.byte_buffer.len()
    }

    pub fn is_empty(&self) -> bool {
        self.byte_buffer.is_empty()
    }

    /// Appends bytes, copying them first if this string is shared.
    pub fn append_byte_slice(&mut self, byte_slice: &[u8]) {
        if let Some(byte_buffer) = Rc::get_mut(&mut self.byte_buffer) {
            byte_buffer.extend_from_slice(byte_slice);
            return;
        }
        // A copy holds exactly the joined bytes, as php-src's concatenation
        // does: copying then growing would leave up to twice the memory
        // in use (which counts against `memory_limit`).
        let mut joined_bytes = Vec::with_capacity(self.byte_buffer.len() + byte_slice.len());
        joined_bytes.extend_from_slice(&self.byte_buffer);
        joined_bytes.extend_from_slice(byte_slice);
        self.byte_buffer = Rc::new(joined_bytes);
    }

    /// Whether both strings share the same bytes in memory (not just equal
    /// bytes).
    pub fn is_same_buffer(&self, other_string: &PhpString) -> bool {
        Rc::ptr_eq(&self.byte_buffer, &other_string.byte_buffer)
    }

    /// The bytes as text, for messages: invalid UTF-8 is replaced.
    pub fn convert_to_lossy_text(&self) -> String {
        String::from_utf8_lossy(&self.byte_buffer).into_owned()
    }
}

impl From<&[u8]> for PhpString {
    fn from(byte_slice: &[u8]) -> Self {
        Self {
            byte_buffer: Rc::new(byte_slice.to_vec()),
        }
    }
}

impl From<Vec<u8>> for PhpString {
    fn from(byte_vec: Vec<u8>) -> Self {
        Self {
            byte_buffer: Rc::new(byte_vec),
        }
    }
}

impl From<&str> for PhpString {
    fn from(text_slice: &str) -> Self {
        Self::from(text_slice.as_bytes())
    }
}

impl From<String> for PhpString {
    fn from(owned_text: String) -> Self {
        Self::from(owned_text.into_bytes())
    }
}

impl fmt::Debug for PhpString {
    fn fmt(&self, output_formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(output_formatter, "\"{}\"", self.byte_buffer.escape_ascii())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_copy_on_write() {
        let first_string = PhpString::from("abc");
        let mut second_string = first_string.clone();
        assert!(first_string.is_same_buffer(&second_string));
        second_string.append_byte_slice(b"def");
        assert_eq!(first_string.get_byte_slice(), b"abc");
        assert_eq!(second_string.get_byte_slice(), b"abcdef");
        assert!(!first_string.is_same_buffer(&second_string));
    }

    #[test]
    fn test_binary_content() {
        let binary_string = PhpString::from(vec![0u8, 0xff, b'a']);
        assert_eq!(binary_string.get_length(), 3);
        assert_eq!(format!("{binary_string:?}"), "\"\\x00\\xffa\"");
    }
}
