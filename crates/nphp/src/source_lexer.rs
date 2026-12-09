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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceToken {
    pub token_kind: TokenKind,
    pub line_number: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    /// Text outside the tags, printed as it is.
    InlineText(Vec<u8>),
    /// `?>`, which also ends a statement.
    CloseTag,
    /// `$name` (without the `$`).
    VariableName(String),
    /// A whole number written in decimal.
    IntegerLiteral(i64),
    /// A name: a keyword (`for`, `echo`, `include`) or a function's.
    NameWord(String),
    /// `'...'` or `"..."` with no `$` or `\` in it, as its bytes.
    QuotedString(Vec<u8>),
    /// `( ) { } ; , = + < ++`.
    PunctuationMark(&'static str),
    /// One of PHP's operators that nphp doesn't understand (`-`, `*`,
    /// `==`, ...).
    UnknownOperator(&'static str),
    /// The end of the file.
    FileEnd,
}

/// The operators nphp understands.
const KNOWN_OPERATOR_ITEMS: &[&str] = &["++", "(", ")", "{", "}", ";", ",", "=", "+", "<"];

/// PHP's other operators and marks, longest first, to name them when
/// they are refused.
const OTHER_OPERATOR_ITEMS: &[&str] = &[
    "<<=", ">>=", "**=", "...", "<=>", "===", "!==", "??=", "?->", "<<", ">>", "<=", ">=", "==",
    "!=", "<>", "&&", "||", "??", "->", "=>", "::", "+=", "-=", "*=", "/=", ".=", "%=", "&=", "|=",
    "^=", "--", "**", "-", "*", "/", "%", ".", "!", "~", "&", "|", "^", "?", ":", "[", "]", "@",
    "`", "\\",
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
            b'0'..=b'9' => self.read_integer_literal(token_line),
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

    fn read_integer_literal(&mut self, token_line: u32) -> Result<(), ScriptError> {
        // The whole number-like word, to name it if it is refused:
        // digits, letters, `_` and `.` (1.5, 0x1F, 1_000, 1e3).
        let word_length = self.source_bytes[self.byte_offset..]
            .iter()
            .take_while(|&&word_byte| {
                word_byte.is_ascii_alphanumeric() || word_byte == b'_' || word_byte == b'.'
            })
            .count();
        let word_bytes = &self.source_bytes[self.byte_offset..self.byte_offset + word_length];
        let word_text = String::from_utf8_lossy(word_bytes).into_owned();
        let is_decimal = word_bytes.iter().all(u8::is_ascii_digit)
            && (word_bytes.len() == 1 || word_bytes[0] != b'0');
        if !is_decimal {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                format!("the number {word_text} (only whole numbers written in decimal are)"),
            ));
        }
        let Ok(integer_value) = word_text.parse::<i64>() else {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                format!("the number {word_text}, which is too large for a 64-bit whole number"),
            ));
        };
        self.advance_bytes(word_length);
        self.push_token(TokenKind::IntegerLiteral(integer_value), token_line);
        Ok(())
    }

    fn read_quoted_string(&mut self, token_line: u32) -> Result<(), ScriptError> {
        let quote_byte = self.source_bytes[self.byte_offset];
        let body_start = self.byte_offset + 1;
        let Some(body_length) = self.source_bytes[body_start..]
            .iter()
            .position(|&body_byte| body_byte == quote_byte)
        else {
            return Err(self.create_error(
                ErrorKind::SyntaxMistake,
                "a string in quotes that is never closed".to_string(),
            ));
        };
        let body_bytes = self.source_bytes[body_start..body_start + body_length].to_vec();
        if body_bytes.contains(&b'\\') || (quote_byte == b'"' && body_bytes.contains(&b'$')) {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                "a string in quotes with \"\\\" or \"$\" in it".to_string(),
            ));
        }
        self.advance_bytes(body_length + 2);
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
            read_kind_items("<?php $i++<+=-"),
            vec![
                TokenKind::VariableName("i".into()),
                TokenKind::PunctuationMark("++"),
                TokenKind::PunctuationMark("<"),
                TokenKind::UnknownOperator("+="),
                TokenKind::UnknownOperator("-"),
                TokenKind::FileEnd,
            ]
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
        assert_eq!(
            read_error_text("<?php 1.5"),
            "nphp: not supported: the number 1.5 (only whole numbers written in decimal are) in t.php on line 1"
        );
        assert_eq!(
            read_error_text("<?php 012"),
            "nphp: not supported: the number 012 (only whole numbers written in decimal are) in t.php on line 1"
        );
        assert_eq!(
            read_error_text("<?php 9223372036854775808"),
            "nphp: not supported: the number 9223372036854775808, which is too large for a 64-bit whole number in t.php on line 1"
        );
        assert_eq!(
            read_error_text("<?php \"a$b\""),
            "nphp: not supported: a string in quotes with \"\\\" or \"$\" in it in t.php on line 1"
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
