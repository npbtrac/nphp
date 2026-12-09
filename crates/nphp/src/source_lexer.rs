//! Splits a PHP file into tokens, as PHP 8.5's lexer does for what nphp
//! understands, and recognizes enough of the rest of PHP to name it when
//! it refuses it (`the operator "-"`, `comments`, `a string in quotes`).
//!
//! - Text outside `<?php ... ?>` is printed as it is. `<?php` (in any
//!   case) must be followed by whitespace or the end of the file, and
//!   takes one whitespace character (or `\r\n`) with it; `?>` takes one
//!   newline after it with it. `<?=` and the short tag `<?` are refused.
//! - The file is bytes: text outside the tags may hold any bytes.

use crate::script_error::{ErrorKind, ScriptError};

/// One token and the line it starts on.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceToken {
    pub token_kind: TokenKind,
    pub line_number: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    /// Text outside the tags, printed as it is.
    InlineText(Vec<u8>),
    /// `?>`, which also ends a statement.
    CloseTag,
    /// `$name` (without the `$`).
    VariableName(String),
    /// A whole number written in decimal.
    IntegerLiteral(i64),
    /// A float (`1.5`, `.5`, `1.`, `1e3`), or a whole number too large
    /// for 64 bits.
    FloatLiteral(f64),
    /// A name: a keyword (`for`, `echo`, `include`) or a function's.
    NameWord(String),
    /// `'...'` or `"..."`, as its bytes once its escapes are read.
    QuotedString(Vec<u8>),
    /// `( ) { } ; , = + - * / % < . ++ --`.
    PunctuationMark(&'static str),
    /// One of PHP's operators that nphp doesn't understand (`**`, `==`,
    /// ...).
    UnknownOperator(&'static str),
    /// The end of the file.
    FileEnd,
}

/// The operators nphp understands.
const KNOWN_OPERATOR_ITEMS: &[&str] = &[
    "++", "--", "(", ")", "{", "}", ";", ",", "=", "+", "-", "*", "/", "%", "<", ".",
];

/// PHP's other operators and marks, longest first, to name them when
/// they are refused.
const OTHER_OPERATOR_ITEMS: &[&str] = &[
    "<<=", ">>=", "**=", "...", "<=>", "===", "!==", "??=", "?->", "<<", ">>", "<=", ">=", "==",
    "!=", "<>", "&&", "||", "??", "->", "=>", "::", "+=", "-=", "*=", "/=", ".=", "%=", "&=", "|=",
    "^=", "**", "!", "~", "&", "|", "^", "?", ":", "[", "]", "@", "`", "\\",
];

/// Reads `source_bytes` (the file `file_name`) into tokens, ending with
/// [`TokenKind::FileEnd`].
pub fn read_source_tokens(
    source_bytes: &[u8],
    file_name: &str,
) -> Result<Vec<SourceToken>, ScriptError> {
    let mut source_lexer = SourceLexer {
        source_bytes,
        byte_offset: 0,
        line_number: 1,
        file_name,
        token_items: Vec::new(),
    };
    source_lexer.read_inline_text()?;
    while source_lexer.byte_offset < source_bytes.len() {
        source_lexer.read_code_token()?;
    }
    let line_number = source_lexer.line_number;
    source_lexer.token_items.push(SourceToken {
        token_kind: TokenKind::FileEnd,
        line_number,
    });
    Ok(source_lexer.token_items)
}

struct SourceLexer<'source> {
    source_bytes: &'source [u8],
    byte_offset: usize,
    line_number: u32,
    file_name: &'source str,
    token_items: Vec<SourceToken>,
}

impl SourceLexer<'_> {
    fn create_error(&self, error_kind: ErrorKind, error_message: String) -> ScriptError {
        ScriptError::create_error(error_kind, error_message, self.file_name, self.line_number)
    }

    fn peek_byte(&self, byte_distance: usize) -> Option<u8> {
        self.source_bytes
            .get(self.byte_offset + byte_distance)
            .copied()
    }

    fn push_token(&mut self, token_kind: TokenKind, line_number: u32) {
        self.token_items.push(SourceToken {
            token_kind,
            line_number,
        });
    }

    /// Moves past `byte_count` bytes, counting the lines in them.
    fn advance_bytes(&mut self, byte_count: usize) {
        let end_offset = (self.byte_offset + byte_count).min(self.source_bytes.len());
        let newline_count = self.source_bytes[self.byte_offset..end_offset]
            .iter()
            .filter(|&&source_byte| source_byte == b'\n')
            .count();
        self.line_number = self.line_number.saturating_add(newline_count as u32);
        self.byte_offset = end_offset;
    }

    /// Text up to the next opening tag (or the end), then the tag.
    fn read_inline_text(&mut self) -> Result<(), ScriptError> {
        let text_start = self.byte_offset;
        let text_line = self.line_number;
        let remaining_bytes = &self.source_bytes[text_start..];
        let tag_distance = remaining_bytes
            .windows(2)
            .position(|byte_pair| byte_pair == b"<?");
        let text_end = tag_distance.map_or(self.source_bytes.len(), |tag_distance| {
            text_start + tag_distance
        });
        if text_end > text_start {
            let text_bytes = self.source_bytes[text_start..text_end].to_vec();
            self.advance_bytes(text_end - text_start);
            self.push_token(TokenKind::InlineText(text_bytes), text_line);
        }
        if tag_distance.is_none() {
            return Ok(());
        }
        // At "<?".
        let tag_bytes = &self.source_bytes[self.byte_offset..];
        let is_long_tag = tag_bytes.len() >= 5 && tag_bytes[2..5].eq_ignore_ascii_case(b"php");
        if is_long_tag {
            match tag_bytes.get(5) {
                None => {
                    self.advance_bytes(5);
                    Ok(())
                }
                Some(b'\r') if tag_bytes.get(6) == Some(&b'\n') => {
                    self.advance_bytes(7);
                    Ok(())
                }
                Some(b' ' | b'\t' | b'\n' | b'\r') => {
                    self.advance_bytes(6);
                    Ok(())
                }
                Some(_) => Err(self.create_error(
                    ErrorKind::NotSupported,
                    "the short open tag \"<?\"".to_string(),
                )),
            }
        } else if tag_bytes.get(2) == Some(&b'=') {
            Err(self.create_error(
                ErrorKind::NotSupported,
                "the short echo tag \"<?=\"".to_string(),
            ))
        } else {
            Err(self.create_error(
                ErrorKind::NotSupported,
                "the short open tag \"<?\"".to_string(),
            ))
        }
    }

    /// One token of code, or the closing tag and the text after it.
    fn read_code_token(&mut self) -> Result<(), ScriptError> {
        let Some(first_byte) = self.peek_byte(0) else {
            return Ok(());
        };
        let token_line = self.line_number;
        match first_byte {
            b' ' | b'\t' | b'\n' | b'\r' => {
                self.advance_bytes(1);
                Ok(())
            }
            b'?' if self.peek_byte(1) == Some(b'>') => {
                self.advance_bytes(2);
                self.push_token(TokenKind::CloseTag, token_line);
                // "?>" takes one newline with it.
                if self.peek_byte(0) == Some(b'\n') {
                    self.advance_bytes(1);
                } else if self.peek_byte(0) == Some(b'\r') && self.peek_byte(1) == Some(b'\n') {
                    self.advance_bytes(2);
                }
                self.read_inline_text()
            }
            b'#' => Err(self.create_error(ErrorKind::NotSupported, "comments".to_string())),
            b'/' if matches!(self.peek_byte(1), Some(b'/' | b'*')) => {
                Err(self.create_error(ErrorKind::NotSupported, "comments".to_string()))
            }
            b'$' => self.read_variable_name(token_line),
            b'0'..=b'9' => self.read_number_literal(token_line),
            b'.' if self
                .peek_byte(1)
                .is_some_and(|next_byte| next_byte.is_ascii_digit()) =>
            {
                self.read_number_literal(token_line)
            }
            b'\'' | b'"' => self.read_quoted_string(token_line),
            _ if is_name_start(first_byte) => {
                let name_length = self.measure_name(self.byte_offset);
                let name_text = String::from_utf8_lossy(
                    &self.source_bytes[self.byte_offset..self.byte_offset + name_length],
                )
                .into_owned();
                self.advance_bytes(name_length);
                self.push_token(TokenKind::NameWord(name_text), token_line);
                Ok(())
            }
            _ => self.read_operator(token_line),
        }
    }

    /// The length of the name that starts at `name_start`.
    fn measure_name(&self, name_start: usize) -> usize {
        self.source_bytes[name_start..]
            .iter()
            .take_while(|&&name_byte| is_name_start(name_byte) || name_byte.is_ascii_digit())
            .count()
    }

    fn read_variable_name(&mut self, token_line: u32) -> Result<(), ScriptError> {
        if !self.peek_byte(1).is_some_and(is_name_start) {
            let error_message = if self.peek_byte(1) == Some(b'$') {
                "variable variables (\"$$\")"
            } else {
                "a \"$\" that doesn't start a variable's name"
            };
            return Err(self.create_error(ErrorKind::NotSupported, error_message.to_string()));
        }
        let name_length = self.measure_name(self.byte_offset + 1);
        let variable_name = String::from_utf8_lossy(
            &self.source_bytes[self.byte_offset + 1..self.byte_offset + 1 + name_length],
        )
        .into_owned();
        self.advance_bytes(1 + name_length);
        self.push_token(TokenKind::VariableName(variable_name), token_line);
        Ok(())
    }

    /// A number as PHP writes it in decimal: `12`, `1.5`, `.5`, `1.`,
    /// `1e3`, `1.5E-3`. A whole number too large for 64 bits is a float,
    /// as in PHP. Other forms (`0x1A`, `0b11`, `017`, `1_000`) are refused.
    fn read_number_literal(&mut self, token_line: u32) -> Result<(), ScriptError> {
        let number_bytes = &self.source_bytes[self.byte_offset..];
        let count_digits = |from_offset: usize| {
            number_bytes[from_offset.min(number_bytes.len())..]
                .iter()
                .take_while(|number_byte| number_byte.is_ascii_digit())
                .count()
        };
        let whole_length = count_digits(0);
        let mut number_length = whole_length;
        let mut is_float = false;
        if number_bytes.get(number_length) == Some(&b'.') {
            is_float = true;
            number_length += 1 + count_digits(number_length + 1);
        }
        if matches!(number_bytes.get(number_length), Some(b'e' | b'E')) {
            let sign_length = usize::from(matches!(
                number_bytes.get(number_length + 1),
                Some(b'+' | b'-')
            ));
            let exponent_digits = count_digits(number_length + 1 + sign_length);
            if exponent_digits > 0 {
                is_float = true;
                number_length += 1 + sign_length + exponent_digits;
            }
        }
        // What follows the number must not continue it (0x1A, 1_000, 1e).
        let continues_number = number_bytes
            .get(number_length)
            .is_some_and(|next_byte| next_byte.is_ascii_alphanumeric() || *next_byte == b'_');
        let is_octal = !is_float && whole_length > 1 && number_bytes[0] == b'0';
        if continues_number || is_octal {
            let word_length = number_bytes
                .iter()
                .take_while(|word_byte| {
                    word_byte.is_ascii_alphanumeric() || **word_byte == b'_' || **word_byte == b'.'
                })
                .count();
            let word_text = String::from_utf8_lossy(&number_bytes[..word_length]).into_owned();
            return Err(self.create_error(
                ErrorKind::NotSupported,
                format!("the number {word_text} (only numbers written in decimal are)"),
            ));
        }
        let number_text = String::from_utf8_lossy(&number_bytes[..number_length]).into_owned();
        let token_kind = match number_text.parse::<i64>() {
            Ok(integer_value) if !is_float => TokenKind::IntegerLiteral(integer_value),
            _ => TokenKind::FloatLiteral(number_text.parse::<f64>().unwrap_or(f64::INFINITY)),
        };
        self.advance_bytes(number_length);
        self.push_token(token_kind, token_line);
        Ok(())
    }

    /// A string in `'...'` or `"..."`, with PHP's escapes. A variable in
    /// a string in double quotes (`"$x"`, `"{$x}"`) is refused.
    fn read_quoted_string(&mut self, token_line: u32) -> Result<(), ScriptError> {
        let quote_byte = self.source_bytes[self.byte_offset];
        let mut read_offset = self.byte_offset + 1;
        let mut body_bytes = Vec::new();
        loop {
            let Some(&body_byte) = self.source_bytes.get(read_offset) else {
                return Err(self.create_error(
                    ErrorKind::SyntaxMistake,
                    "a string in quotes that is never closed".to_string(),
                ));
            };
            read_offset += 1;
            if body_byte == quote_byte {
                break;
            }
            if quote_byte == b'"' && body_byte == b'$' {
                let next_byte = self.source_bytes.get(read_offset).copied();
                if next_byte.is_some_and(|name_byte| {
                    name_byte == b'{'
                        || name_byte == b'_'
                        || name_byte.is_ascii_alphabetic()
                        || name_byte >= 0x80
                }) {
                    return Err(self.create_error(
                        ErrorKind::NotSupported,
                        "a variable inside a string in double quotes (\"$name\")".to_string(),
                    ));
                }
            }
            if quote_byte == b'"'
                && body_byte == b'{'
                && self.source_bytes.get(read_offset) == Some(&b'$')
            {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    "a variable inside a string in double quotes (\"{$name}\")".to_string(),
                ));
            }
            if body_byte != b'\\' {
                body_bytes.push(body_byte);
                continue;
            }
            let Some(&escaped_byte) = self.source_bytes.get(read_offset) else {
                continue;
            };
            if quote_byte == b'\'' {
                // Only \' and \\ mean something in single quotes.
                if escaped_byte == b'\'' || escaped_byte == b'\\' {
                    body_bytes.push(escaped_byte);
                    read_offset += 1;
                } else {
                    body_bytes.push(b'\\');
                }
                continue;
            }
            read_offset += 1;
            let simple_byte = match escaped_byte {
                b'n' => Some(b'\n'),
                b't' => Some(b'\t'),
                b'r' => Some(b'\r'),
                b'v' => Some(0x0B),
                b'e' => Some(0x1B),
                b'f' => Some(0x0C),
                b'\\' | b'$' | b'"' => Some(escaped_byte),
                _ => None,
            };
            if let Some(simple_byte) = simple_byte {
                body_bytes.push(simple_byte);
                continue;
            }
            let remaining_bytes = &self.source_bytes[read_offset - 1..];
            match escaped_byte {
                b'0'..=b'7' => {
                    // Up to three octal digits.
                    let digit_count = remaining_bytes
                        .iter()
                        .take(3)
                        .take_while(|digit_byte| (b'0'..=b'7').contains(digit_byte))
                        .count();
                    let octal_value = remaining_bytes[..digit_count]
                        .iter()
                        .fold(0u32, |octal_value, digit_byte| {
                            octal_value * 8 + u32::from(digit_byte - b'0')
                        });
                    if octal_value > 0o377 {
                        // PHP warns, and keeps the low byte.
                        return Err(self.create_error(
                            ErrorKind::NotSupported,
                            "an octal escape above \"\\377\" in a string".to_string(),
                        ));
                    }
                    body_bytes.push(octal_value as u8);
                    read_offset += digit_count - 1;
                }
                b'x' if remaining_bytes
                    .get(1)
                    .is_some_and(|digit_byte| digit_byte.is_ascii_hexdigit()) =>
                {
                    let digit_count = remaining_bytes[1..]
                        .iter()
                        .take(2)
                        .take_while(|digit_byte| digit_byte.is_ascii_hexdigit())
                        .count();
                    let hex_text =
                        std::str::from_utf8(&remaining_bytes[1..1 + digit_count]).unwrap_or("0");
                    body_bytes.push(u8::from_str_radix(hex_text, 16).unwrap_or(0));
                    read_offset += digit_count;
                }
                b'u' if remaining_bytes.get(1) == Some(&b'{') => {
                    let code_length = remaining_bytes[2..]
                        .iter()
                        .take_while(|digit_byte| digit_byte.is_ascii_hexdigit())
                        .count();
                    let code_point = std::str::from_utf8(&remaining_bytes[2..2 + code_length])
                        .ok()
                        .filter(|_| {
                            code_length > 0 && remaining_bytes.get(2 + code_length) == Some(&b'}')
                        })
                        .and_then(|hex_text| u32::from_str_radix(hex_text, 16).ok())
                        .filter(|&code_point| code_point <= 0x10FFFF);
                    let Some(code_point) = code_point else {
                        return Err(self.create_error(
                            ErrorKind::SyntaxMistake,
                            "invalid UTF-8 codepoint escape sequence".to_string(),
                        ));
                    };
                    // PHP writes surrogates too, as UTF-8 would encode them.
                    push_code_point(&mut body_bytes, code_point);
                    read_offset += 2 + code_length;
                }
                _ => {
                    // Not an escape: the backslash stays.
                    body_bytes.push(b'\\');
                    read_offset -= 1;
                }
            }
        }
        let token_length = read_offset - self.byte_offset;
        self.advance_bytes(token_length);
        self.push_token(TokenKind::QuotedString(body_bytes), token_line);
        Ok(())
    }

    fn read_operator(&mut self, token_line: u32) -> Result<(), ScriptError> {
        let remaining_bytes = &self.source_bytes[self.byte_offset..];
        for operator_length in [3, 2, 1] {
            let Some(operator_bytes) = remaining_bytes.get(..operator_length) else {
                continue;
            };
            if let Some(known_operator) = KNOWN_OPERATOR_ITEMS
                .iter()
                .find(|known_operator| known_operator.as_bytes() == operator_bytes)
            {
                self.advance_bytes(operator_length);
                self.push_token(TokenKind::PunctuationMark(known_operator), token_line);
                return Ok(());
            }
            if let Some(other_operator) = OTHER_OPERATOR_ITEMS
                .iter()
                .find(|other_operator| other_operator.as_bytes() == operator_bytes)
            {
                self.advance_bytes(operator_length);
                self.push_token(TokenKind::UnknownOperator(other_operator), token_line);
                return Ok(());
            }
        }
        let shown_byte = remaining_bytes[0];
        let error_message = if shown_byte.is_ascii_graphic() {
            format!("unexpected character \"{}\"", shown_byte as char)
        } else {
            format!("unexpected byte 0x{shown_byte:02X}")
        };
        Err(self.create_error(ErrorKind::SyntaxMistake, error_message))
    }
}

/// A byte that starts a name in PHP: a letter, `_`, or a byte from
/// 0x80 up.
fn is_name_start(name_byte: u8) -> bool {
    name_byte.is_ascii_alphabetic() || name_byte == b'_' || name_byte >= 0x80
}

/// A code point in UTF-8, as PHP's `\u{...}` writes it.
fn push_code_point(body_bytes: &mut Vec<u8>, code_point: u32) {
    if code_point < 0x80 {
        body_bytes.push(code_point as u8);
    } else if code_point < 0x800 {
        body_bytes.push(0xC0 | (code_point >> 6) as u8);
        body_bytes.push(0x80 | (code_point & 0x3F) as u8);
    } else if code_point < 0x10000 {
        body_bytes.push(0xE0 | (code_point >> 12) as u8);
        body_bytes.push(0x80 | ((code_point >> 6) & 0x3F) as u8);
        body_bytes.push(0x80 | (code_point & 0x3F) as u8);
    } else {
        body_bytes.push(0xF0 | (code_point >> 18) as u8);
        body_bytes.push(0x80 | ((code_point >> 12) & 0x3F) as u8);
        body_bytes.push(0x80 | ((code_point >> 6) & 0x3F) as u8);
        body_bytes.push(0x80 | (code_point & 0x3F) as u8);
    }
}

#[cfg(test)]
mod source_lexer_tests {
    use super::{TokenKind, read_source_tokens};

    fn read_kind_items(source_text: &str) -> Vec<TokenKind> {
        read_source_tokens(source_text.as_bytes(), "t.php")
            .expect("valid")
            .into_iter()
            .map(|source_token| source_token.token_kind)
            .collect()
    }

    fn read_error_text(source_text: &str) -> String {
        read_source_tokens(source_text.as_bytes(), "t.php")
            .expect_err(source_text)
            .to_string()
    }

    #[test]
    fn reads_tags_like_php() {
        assert_eq!(
            read_kind_items("A<?php echo 1 ?>\nB<?PHP\r\n$x?>\r\nC"),
            vec![
                TokenKind::InlineText(b"A".to_vec()),
                TokenKind::NameWord("echo".into()),
                TokenKind::IntegerLiteral(1),
                TokenKind::CloseTag,
                TokenKind::InlineText(b"B".to_vec()),
                TokenKind::VariableName("x".into()),
                TokenKind::CloseTag,
                TokenKind::InlineText(b"C".to_vec()),
                TokenKind::FileEnd,
            ]
        );
        assert_eq!(read_kind_items("<?php"), vec![TokenKind::FileEnd]);
    }

    #[test]
    fn reads_operators_longest_first() {
        assert_eq!(
            read_kind_items("<?php $i++<+=-$j---**/%"),
            vec![
                TokenKind::VariableName("i".into()),
                TokenKind::PunctuationMark("++"),
                TokenKind::PunctuationMark("<"),
                TokenKind::UnknownOperator("+="),
                TokenKind::PunctuationMark("-"),
                TokenKind::VariableName("j".into()),
                TokenKind::PunctuationMark("--"),
                TokenKind::PunctuationMark("-"),
                TokenKind::UnknownOperator("**"),
                TokenKind::PunctuationMark("/"),
                TokenKind::PunctuationMark("%"),
                TokenKind::FileEnd,
            ]
        );
    }

    /// Numbers as PHP reads them.
    /// Each string's bytes are what `php -n` 8.5.13 prints for it.
    #[test]
    fn reads_strings_like_php() {
        for (source_text, php_bytes) in [
            (r"'it\'s \\ \n \q'", &b"it's \\ \\n \\q"[..]),
            (r#""a\tb\n\r\v\e\f\\\$\"""#, b"a\tb\n\r\x0B\x1B\x0C\\$\""),
            (r#""\x41\x4g\101\0\8""#, b"A\x04gA\0\\8"),
            (
                r#""\u{1F600}\u{e9}\u\q$ {}$1""#,
                "\u{1F600}\u{e9}\\u\\q$ {}$1".as_bytes(),
            ),
            ("'two\nlines'", b"two\nlines"),
        ] {
            assert_eq!(
                read_kind_items(&format!("<?php {source_text}")),
                vec![
                    TokenKind::QuotedString(php_bytes.to_vec()),
                    TokenKind::FileEnd
                ],
                "{source_text}"
            );
        }
    }

    #[test]
    fn reads_numbers_like_php() {
        assert_eq!(
            read_kind_items(
                "<?php 12 1.5 .5 1. 1e3 1E-3 2.5e+2 0 0.5 9223372036854775807 9223372036854775808 1e999"
            ),
            vec![
                TokenKind::IntegerLiteral(12),
                TokenKind::FloatLiteral(1.5),
                TokenKind::FloatLiteral(0.5),
                TokenKind::FloatLiteral(1.0),
                TokenKind::FloatLiteral(1000.0),
                TokenKind::FloatLiteral(0.001),
                TokenKind::FloatLiteral(250.0),
                TokenKind::IntegerLiteral(0),
                TokenKind::FloatLiteral(0.5),
                TokenKind::IntegerLiteral(i64::MAX),
                TokenKind::FloatLiteral(9_223_372_036_854_775_808.0),
                TokenKind::FloatLiteral(f64::INFINITY),
                TokenKind::FileEnd,
            ]
        );
        // `1.` then `.5`: two numbers, as PHP reads them.
        assert_eq!(
            read_kind_items("<?php 1..5"),
            vec![
                TokenKind::FloatLiteral(1.0),
                TokenKind::FloatLiteral(0.5),
                TokenKind::FileEnd
            ]
        );
        // A float with 100,000 digits.
        let long_source = format!("<?php 1.{}", "3".repeat(100_000));
        assert_eq!(
            read_kind_items(&long_source),
            vec![TokenKind::FloatLiteral(4.0 / 3.0), TokenKind::FileEnd]
        );
    }

    #[test]
    fn names_what_it_refuses() {
        assert_eq!(
            read_error_text("<?= 1"),
            "nphp: not supported: the short echo tag \"<?=\" in t.php on line 1"
        );
        assert_eq!(
            read_error_text("a\n<?xml"),
            "nphp: not supported: the short open tag \"<?\" in t.php on line 2"
        );
        assert_eq!(
            read_error_text("<?php\n// x"),
            "nphp: not supported: comments in t.php on line 2"
        );
        for refused_number in ["0x1A", "012", "1_000", "0b11", "1e", "1.5x"] {
            assert_eq!(
                read_error_text(&format!("<?php {refused_number}")),
                format!(
                    "nphp: not supported: the number {refused_number} (only numbers written in decimal are) in t.php on line 1"
                )
            );
        }
        for refused_string in ["\"a$b\"", "\"{$b}\"", "\"${b}\"", "\"$_\""] {
            assert_eq!(
                read_error_text(&format!("<?php\n{refused_string}")),
                format!(
                    "nphp: not supported: a variable inside a string in double quotes (\"{}name{}\") in t.php on line 2",
                    if refused_string.starts_with("\"{") {
                        "{$"
                    } else {
                        "$"
                    },
                    if refused_string.starts_with("\"{") {
                        "}"
                    } else {
                        ""
                    },
                )
            );
        }
        assert_eq!(
            read_error_text("<?php \"\\400\""),
            "nphp: not supported: an octal escape above \"\\377\" in a string in t.php on line 1"
        );
        assert_eq!(
            read_error_text("<?php \"\\u{110000}\""),
            "nphp: syntax error: invalid UTF-8 codepoint escape sequence in t.php on line 1"
        );
        assert_eq!(
            read_error_text("<?php 'abc"),
            "nphp: syntax error: a string in quotes that is never closed in t.php on line 1"
        );
        assert_eq!(
            read_error_text("<?php $$a"),
            "nphp: not supported: variable variables (\"$$\") in t.php on line 1"
        );
        assert_eq!(
            read_error_text("<?php \u{1}"),
            "nphp: syntax error: unexpected byte 0x01 in t.php on line 1"
        );
    }

    /// Random bytes never panic.
    #[test]
    fn never_panics_on_random_input() {
        let mut random_state: u64 = 0x2545_F491_4F6C_DD1D;
        let mut advance_random = move || {
            random_state ^= random_state << 13;
            random_state ^= random_state >> 7;
            random_state ^= random_state << 17;
            random_state
        };
        const INTERESTING_BYTES: &[u8] = b"<?php ?>$a1+<=;(){}'\"\\/#\n\r\t09_.e\xff\x00";
        for _ in 0..20_000 {
            let source_length = (advance_random() % 40) as usize;
            let source_bytes: Vec<u8> = (0..source_length)
                .map(|_| INTERESTING_BYTES[(advance_random() as usize) % INTERESTING_BYTES.len()])
                .collect();
            let _ = read_source_tokens(&source_bytes, "t.php");
        }
    }
}
