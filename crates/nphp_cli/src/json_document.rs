//! A strict JSON reader (RFC 8259) for nphp's own files: the settings of
//! a site (#20) and, later, its hosts file.
//!
//! These files come from whoever runs a site, so they are hostile input:
//! the reader never panics, refuses nesting deeper than
//! [`MAX_NESTING_DEPTH`] (so a file of `[[[[...` can't overflow the
//! stack), refuses a key given twice in one object (where PHP's own
//! `json_decode()` would silently keep the last), and reports where each
//! error is, as a line and a column.

/// How deep arrays and objects may nest.
pub const MAX_NESTING_DEPTH: usize = 64;

/// A JSON value. Numbers keep their text (`128`, `1.5e3`), since a
/// setting's value is text.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    NullLiteral,
    BooleanFlag(bool),
    NumberText(String),
    StringText(String),
    ArrayList(Vec<JsonValue>),
    /// The members in the order the file gives them.
    ObjectMembers(Vec<(String, JsonValue)>),
}

/// Why a document isn't valid JSON, and where (counted from 1; the
/// column counts characters).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    pub error_message: String,
    pub line_number: usize,
    pub column_number: usize,
}

impl std::fmt::Display for JsonError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "line {}, column {}: {}",
            self.line_number, self.column_number, self.error_message
        )
    }
}

impl JsonValue {
    /// The kind of value, for messages: "a string", "an array", ...
    pub fn describe_value_kind(&self) -> &'static str {
        match self {
            JsonValue::NullLiteral => "null",
            JsonValue::BooleanFlag(_) => "true or false",
            JsonValue::NumberText(_) => "a number",
            JsonValue::StringText(_) => "a string",
            JsonValue::ArrayList(_) => "an array",
            JsonValue::ObjectMembers(_) => "an object",
        }
    }
}

/// Reads one JSON document: a value with only whitespace around it (and
/// an optional UTF-8 byte order mark first).
pub fn parse_json_document(source_bytes: &[u8]) -> Result<JsonValue, JsonError> {
    let source_bytes = source_bytes
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or(source_bytes);
    let mut json_reader = JsonReader {
        source_bytes,
        byte_offset: 0,
    };
    if let Err(utf8_error) = std::str::from_utf8(source_bytes) {
        json_reader.byte_offset = utf8_error.valid_up_to();
        return Err(json_reader.create_error("the file is not valid UTF-8"));
    }
    json_reader.skip_whitespace();
    let document_value = json_reader.read_value(0)?;
    json_reader.skip_whitespace();
    if json_reader.byte_offset < source_bytes.len() {
        return Err(json_reader.create_error("unexpected text after the JSON value"));
    }
    Ok(document_value)
}

struct JsonReader<'source> {
    source_bytes: &'source [u8],
    byte_offset: usize,
}

impl JsonReader<'_> {
    fn create_error(&self, error_message: &str) -> JsonError {
        let read_bytes = &self.source_bytes[..self.byte_offset.min(self.source_bytes.len())];
        let line_number = 1 + read_bytes
            .iter()
            .filter(|&&source_byte| source_byte == b'\n')
            .count();
        let line_start = read_bytes
            .iter()
            .rposition(|&source_byte| source_byte == b'\n')
            .map_or(0, |newline_offset| newline_offset + 1);
        // Count characters, not bytes: a UTF-8 continuation byte doesn't
        // start one.
        let column_number = 1 + read_bytes[line_start..]
            .iter()
            .filter(|&&source_byte| source_byte & 0xC0 != 0x80)
            .count();
        JsonError {
            error_message: error_message.to_string(),
            line_number,
            column_number,
        }
    }

    fn peek_byte(&self) -> Option<u8> {
        self.source_bytes.get(self.byte_offset).copied()
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek_byte(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.byte_offset += 1;
        }
    }

    fn read_value(&mut self, nesting_depth: usize) -> Result<JsonValue, JsonError> {
        match self.peek_byte() {
            None => Err(self.create_error("the document ends where a value was expected")),
            Some(b'{') => self.read_object(nesting_depth + 1),
            Some(b'[') => self.read_array(nesting_depth + 1),
            Some(b'"') => Ok(JsonValue::StringText(self.read_text()?)),
            Some(b'-' | b'0'..=b'9') => self.read_number(),
            Some(b't') => self.read_word(b"true", JsonValue::BooleanFlag(true)),
            Some(b'f') => self.read_word(b"false", JsonValue::BooleanFlag(false)),
            Some(b'n') => self.read_word(b"null", JsonValue::NullLiteral),
            Some(_) => Err(self.create_error("expected a value")),
        }
    }

    fn read_word(
        &mut self,
        word_bytes: &[u8],
        word_value: JsonValue,
    ) -> Result<JsonValue, JsonError> {
        if self.source_bytes[self.byte_offset..].starts_with(word_bytes) {
            self.byte_offset += word_bytes.len();
            Ok(word_value)
        } else {
            Err(self.create_error("expected a value"))
        }
    }

    fn check_nesting_depth(&self, nesting_depth: usize) -> Result<(), JsonError> {
        if nesting_depth > MAX_NESTING_DEPTH {
            Err(self.create_error(&format!(
                "arrays and objects nest more than {MAX_NESTING_DEPTH} deep"
            )))
        } else {
            Ok(())
        }
    }

    fn read_object(&mut self, nesting_depth: usize) -> Result<JsonValue, JsonError> {
        self.check_nesting_depth(nesting_depth)?;
        self.byte_offset += 1;
        let mut member_items: Vec<(String, JsonValue)> = Vec::new();
        self.skip_whitespace();
        if self.peek_byte() == Some(b'}') {
            self.byte_offset += 1;
            return Ok(JsonValue::ObjectMembers(member_items));
        }
        loop {
            self.skip_whitespace();
            if self.peek_byte() != Some(b'"') {
                return Err(self.create_error("expected a key in double quotes"));
            }
            let key_offset = self.byte_offset;
            let member_key = self.read_text()?;
            if member_items
                .iter()
                .any(|(existing_key, _)| *existing_key == member_key)
            {
                self.byte_offset = key_offset;
                return Err(self.create_error(&format!("the key \"{member_key}\" is given twice")));
            }
            self.skip_whitespace();
            if self.peek_byte() != Some(b':') {
                return Err(self.create_error("expected ':' after the key"));
            }
            self.byte_offset += 1;
            self.skip_whitespace();
            let member_value = self.read_value(nesting_depth)?;
            member_items.push((member_key, member_value));
            self.skip_whitespace();
            match self.peek_byte() {
                Some(b',') => self.byte_offset += 1,
                Some(b'}') => {
                    self.byte_offset += 1;
                    return Ok(JsonValue::ObjectMembers(member_items));
                }
                _ => return Err(self.create_error("expected ',' or '}'")),
            }
        }
    }

    fn read_array(&mut self, nesting_depth: usize) -> Result<JsonValue, JsonError> {
        self.check_nesting_depth(nesting_depth)?;
        self.byte_offset += 1;
        let mut element_items: Vec<JsonValue> = Vec::new();
        self.skip_whitespace();
        if self.peek_byte() == Some(b']') {
            self.byte_offset += 1;
            return Ok(JsonValue::ArrayList(element_items));
        }
        loop {
            self.skip_whitespace();
            element_items.push(self.read_value(nesting_depth)?);
            self.skip_whitespace();
            match self.peek_byte() {
                Some(b',') => self.byte_offset += 1,
                Some(b']') => {
                    self.byte_offset += 1;
                    return Ok(JsonValue::ArrayList(element_items));
                }
                _ => return Err(self.create_error("expected ',' or ']'")),
            }
        }
    }

    fn read_number(&mut self) -> Result<JsonValue, JsonError> {
        let number_start = self.byte_offset;
        if self.peek_byte() == Some(b'-') {
            self.byte_offset += 1;
        }
        match self.peek_byte() {
            Some(b'0') => self.byte_offset += 1,
            Some(b'1'..=b'9') => self.skip_digits(),
            _ => return Err(self.create_error("expected a digit")),
        }
        if self.peek_byte() == Some(b'.') {
            self.byte_offset += 1;
            if !matches!(self.peek_byte(), Some(b'0'..=b'9')) {
                return Err(self.create_error("expected a digit after '.'"));
            }
            self.skip_digits();
        }
        if matches!(self.peek_byte(), Some(b'e' | b'E')) {
            self.byte_offset += 1;
            if matches!(self.peek_byte(), Some(b'+' | b'-')) {
                self.byte_offset += 1;
            }
            if !matches!(self.peek_byte(), Some(b'0'..=b'9')) {
                return Err(self.create_error("expected a digit in the exponent"));
            }
            self.skip_digits();
        }
        let number_text =
            String::from_utf8_lossy(&self.source_bytes[number_start..self.byte_offset]);
        Ok(JsonValue::NumberText(number_text.into_owned()))
    }

    fn skip_digits(&mut self) {
        while matches!(self.peek_byte(), Some(b'0'..=b'9')) {
            self.byte_offset += 1;
        }
    }

    /// A string, from its opening quote to its closing one.
    fn read_text(&mut self) -> Result<String, JsonError> {
        self.byte_offset += 1;
        let mut text_bytes: Vec<u8> = Vec::new();
        loop {
            let Some(text_byte) = self.peek_byte() else {
                return Err(self.create_error("the string has no closing '\"'"));
            };
            match text_byte {
                b'"' => {
                    self.byte_offset += 1;
                    // The document is valid UTF-8 and escapes only make
                    // whole characters, so this can't fail; stay safe.
                    return String::from_utf8(text_bytes)
                        .map_err(|_| self.create_error("the string is not valid UTF-8"));
                }
                b'\\' => {
                    self.byte_offset += 1;
                    let escaped_char = self.read_escape()?;
                    let mut char_buffer = [0u8; 4];
                    text_bytes
                        .extend_from_slice(escaped_char.encode_utf8(&mut char_buffer).as_bytes());
                }
                0x00..=0x1F => {
                    return Err(self.create_error(
                        "a control character in a string must be written as an escape",
                    ));
                }
                _ => {
                    text_bytes.push(text_byte);
                    self.byte_offset += 1;
                }
            }
        }
    }

    /// The character of an escape, after its backslash.
    fn read_escape(&mut self) -> Result<char, JsonError> {
        let Some(escape_byte) = self.peek_byte() else {
            return Err(self.create_error("the string has no closing '\"'"));
        };
        self.byte_offset += 1;
        let escaped_char = match escape_byte {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let first_unit = self.read_code_unit()?;
                if (0xD800..0xDC00).contains(&first_unit) {
                    if !self.source_bytes[self.byte_offset..].starts_with(b"\\u") {
                        return Err(self.create_error("a lone UTF-16 surrogate in \\u escape"));
                    }
                    self.byte_offset += 2;
                    let second_unit = self.read_code_unit()?;
                    if !(0xDC00..0xE000).contains(&second_unit) {
                        return Err(self.create_error("a lone UTF-16 surrogate in \\u escape"));
                    }
                    let code_point =
                        0x10000 + ((first_unit - 0xD800) << 10) + (second_unit - 0xDC00);
                    char::from_u32(code_point)
                        .ok_or_else(|| self.create_error("an invalid \\u escape"))?
                } else {
                    char::from_u32(first_unit)
                        .ok_or_else(|| self.create_error("a lone UTF-16 surrogate in \\u escape"))?
                }
            }
            _ => {
                self.byte_offset -= 1;
                return Err(self.create_error("an unknown escape in a string"));
            }
        };
        Ok(escaped_char)
    }

    /// The four hex digits of a `\u` escape.
    fn read_code_unit(&mut self) -> Result<u32, JsonError> {
        let hex_bytes = self
            .source_bytes
            .get(self.byte_offset..self.byte_offset + 4)
            .filter(|hex_bytes| hex_bytes.iter().all(u8::is_ascii_hexdigit))
            .ok_or_else(|| self.create_error("expected four hex digits after \\u"))?;
        let code_unit = hex_bytes.iter().fold(0u32, |unit_value, &hex_byte| {
            unit_value * 16 + (hex_byte as char).to_digit(16).unwrap_or(0)
        });
        self.byte_offset += 4;
        Ok(code_unit)
    }
}

#[cfg(test)]
mod json_document_tests {
    use super::{JsonValue, MAX_NESTING_DEPTH, parse_json_document};

    fn read_error_text(source_text: &str) -> String {
        parse_json_document(source_text.as_bytes())
            .expect_err(source_text)
            .to_string()
    }

    #[test]
    fn reads_every_kind_of_value() {
        let document_value = parse_json_document(
            br#"{"a": [1, -2.5e3, true, false, null], "b": "x\"\u00e9\ud83d\ude00", "c": {}}"#,
        )
        .expect("valid");
        assert_eq!(
            document_value,
            JsonValue::ObjectMembers(vec![
                (
                    "a".into(),
                    JsonValue::ArrayList(vec![
                        JsonValue::NumberText("1".into()),
                        JsonValue::NumberText("-2.5e3".into()),
                        JsonValue::BooleanFlag(true),
                        JsonValue::BooleanFlag(false),
                        JsonValue::NullLiteral,
                    ])
                ),
                ("b".into(), JsonValue::StringText("x\"é😀".into())),
                ("c".into(), JsonValue::ObjectMembers(vec![])),
            ])
        );
    }

    #[test]
    fn reports_where_each_error_is() {
        assert_eq!(
            read_error_text("{\n  \"a\": 1,\n  \"a\": 2\n}"),
            "line 3, column 3: the key \"a\" is given twice"
        );
        assert_eq!(
            read_error_text("{\"a\": 1,}"),
            "line 1, column 9: expected a key in double quotes"
        );
        assert_eq!(
            read_error_text("{\"é\": x}"),
            "line 1, column 7: expected a value"
        );
        assert_eq!(
            read_error_text("01"),
            "line 1, column 2: unexpected text after the JSON value"
        );
        assert_eq!(
            read_error_text("1."),
            "line 1, column 3: expected a digit after '.'"
        );
        assert_eq!(
            read_error_text("\"a\nb\""),
            "line 1, column 3: a control character in a string must be written as an escape"
        );
        assert_eq!(
            read_error_text("\"\\x\""),
            "line 1, column 3: an unknown escape in a string"
        );
        assert_eq!(
            read_error_text("\"\\ud800\""),
            "line 1, column 8: a lone UTF-16 surrogate in \\u escape"
        );
        assert_eq!(
            read_error_text(""),
            "line 1, column 1: the document ends where a value was expected"
        );
        assert_eq!(
            read_error_text("[1 2]"),
            "line 1, column 4: expected ',' or ']'"
        );
        assert_eq!(
            read_error_text("\"abc"),
            "line 1, column 5: the string has no closing '\"'"
        );
        assert_eq!(
            parse_json_document(b"{\"a\": \"\xff\"}")
                .expect_err("bad UTF-8")
                .to_string(),
            "line 1, column 8: the file is not valid UTF-8"
        );
    }

    #[test]
    fn limits_nesting() {
        let allowed_text = format!(
            "{}{}",
            "[".repeat(MAX_NESTING_DEPTH),
            "]".repeat(MAX_NESTING_DEPTH)
        );
        assert!(parse_json_document(allowed_text.as_bytes()).is_ok());
        let deep_text = "[".repeat(1_000_000);
        assert_eq!(
            read_error_text(&deep_text),
            format!(
                "line 1, column 65: arrays and objects nest more than {MAX_NESTING_DEPTH} deep"
            )
        );
    }

    #[test]
    fn skips_a_byte_order_mark() {
        assert_eq!(
            parse_json_document(b"\xEF\xBB\xBF {} ").expect("valid"),
            JsonValue::ObjectMembers(vec![])
        );
    }

    /// Random bytes and random edits of a valid document never panic.
    #[test]
    fn never_panics_on_random_input() {
        let seed_document =
            br#"{"memory_limit": "256M", "a": [1, 2.5, {"b": null}], "c": "\u00e9\n"}"#;
        let fuzz_iterations: usize = std::env::var("NPHP_FUZZ_ITERATIONS")
            .ok()
            .and_then(|iteration_text| iteration_text.parse().ok())
            .unwrap_or(20_000);
        let mut random_state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut advance_random = move || {
            random_state ^= random_state << 13;
            random_state ^= random_state >> 7;
            random_state ^= random_state << 17;
            random_state
        };
        const INTERESTING_BYTES: &[u8] = b"{}[]\":,\\u0123456789eE+-.tfnrl \n\xff\xc3\xa9";
        for _ in 0..fuzz_iterations {
            let mut document_bytes = seed_document.to_vec();
            let edit_count = 1 + advance_random() % 6;
            for _ in 0..edit_count {
                let edit_offset = (advance_random() as usize) % (document_bytes.len() + 1);
                let new_byte =
                    INTERESTING_BYTES[(advance_random() as usize) % INTERESTING_BYTES.len()];
                match advance_random() % 3 {
                    0 if edit_offset < document_bytes.len() => {
                        document_bytes[edit_offset] = new_byte
                    }
                    1 => document_bytes.insert(edit_offset, new_byte),
                    _ if edit_offset < document_bytes.len() => {
                        document_bytes.remove(edit_offset);
                    }
                    _ => {}
                }
            }
            let _ = parse_json_document(&document_bytes);
        }
    }
}
