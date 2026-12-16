//! Splits a PHP file into tokens, as PHP 8.5's lexer does for what nphp
//! understands, and recognizes enough of the rest of PHP to name it when
//! it refuses it (`the operator "<=>"`, `attributes`).
//!
//! - Text outside `<?php ... ?>` is printed as it is. `<?php` (in any
//!   case) must be followed by whitespace or the end of the file, and
//!   takes one whitespace character (or `\r\n`) with it; `?>` takes one
//!   newline after it with it. `<?=` and the short tag `<?` are refused.
//! - The file is bytes: text outside the tags may hold any bytes.

use crate::script_error::{ErrorKind, ScriptError};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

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
    /// `( ) { } ; , = + - * / % . ++ -- == != === !== < <= > >= ! && || @`,
    /// and `$` before `$` or `{` (a variable found by its name).
    PunctuationMark(&'static str),
    /// One of PHP's operators that nphp doesn't understand (`**`, `==`,
    /// ...).
    UnknownOperator(&'static str),
    /// The end of the file.
    FileEnd,
}

/// The operators nphp understands.
const KNOWN_OPERATOR_ITEMS: &[&str] = &[
    "**=", "<<=", ">>=", "??=", "===", "!==", "<=>", "<>", "??", "?", ":", "+=", "-=", "*=", "/=",
    ".=", "%=", "&=", "|=", "^=", "++", "--", "==", "!=", "<=", ">=", "&&", "||", "(", ")", "{",
    "}", ";", ",", "=", "+", "-", "*", "/", "%", "<", ">", ".", "!", "@", "**", "<<", ">>", "~",
    "&", "|", "^",
];

/// PHP's other operators and marks, longest first, to name them when
/// they are refused.
const OTHER_OPERATOR_ITEMS: &[&str] = &[
    "<<<", "...", "?->", "->", "=>", "::", "|>", "[", "]", "`", "\\",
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
    /// `// ...` or `# ...`: up to the end of the line, or to a `?>`,
    /// which still closes the tag, as in PHP.
    fn skip_line_comment(&mut self) {
        let comment_bytes = &self.source_bytes[self.byte_offset..];
        let comment_length = comment_bytes
            .iter()
            .enumerate()
            .find(|&(byte_offset, &comment_byte)| {
                comment_byte == b'\n'
                    || (comment_byte == b'?' && comment_bytes.get(byte_offset + 1) == Some(&b'>'))
            })
            .map_or(comment_bytes.len(), |(byte_offset, _)| byte_offset);
        self.advance_bytes(comment_length);
    }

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
            b'#' if self.peek_byte(1) == Some(b'[') => {
                Err(self.create_error(ErrorKind::NotSupported, "attributes (\"#[\")".to_string()))
            }
            b'#' => {
                self.skip_line_comment();
                Ok(())
            }
            b'/' if self.peek_byte(1) == Some(b'/') => {
                self.skip_line_comment();
                Ok(())
            }
            b'/' if self.peek_byte(1) == Some(b'*') => {
                let comment_bytes = &self.source_bytes[self.byte_offset + 2..];
                let Some(end_offset) = comment_bytes
                    .windows(2)
                    .position(|end_bytes| end_bytes == b"*/")
                else {
                    return Err(self.create_error(
                        ErrorKind::SyntaxMistake,
                        "a comment that is never closed (\"/*\" with no \"*/\")".to_string(),
                    ));
                };
                self.advance_bytes(end_offset + 4);
                Ok(())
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
        // `$$name` and `${...}`: a variable found by its name, which the
        // reader reads after the `$`.
        if matches!(self.peek_byte(1), Some(b'$' | b'{')) {
            self.advance_bytes(1);
            self.push_token(TokenKind::PunctuationMark("$"), token_line);
            return Ok(());
        }
        if !self.peek_byte(1).is_some_and(is_name_start) {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                "a \"$\" that doesn't start a variable's name".to_string(),
            ));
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

    /// A number as PHP writes it: `12`, `1.5`, `.5`, `1.`, `1e3`,
    /// `1.5E-3`, `0x1A`, `0b101`, `017`, `0o17`, with `_` between digits
    /// (`1_000`). A whole number too large for 64 bits is a float, as in
    /// PHP; what follows a number and isn't part of it (`1abc`, `0x`,
    /// `1_`) is the next token, as in PHP, which makes it a syntax error.
    fn read_number_literal(&mut self, token_line: u32) -> Result<(), ScriptError> {
        let number_bytes = &self.source_bytes[self.byte_offset..];
        let radix_number = match number_bytes.get(..2) {
            Some([b'0', b'x' | b'X']) => 16,
            Some([b'0', b'b' | b'B']) => 2,
            Some([b'0', b'o' | b'O']) => 8,
            _ => 10,
        };
        if radix_number != 10 {
            let digits_length = measure_digits(&number_bytes[2..], radix_number);
            if digits_length > 0 {
                let token_kind =
                    find_radix_number(&number_bytes[2..2 + digits_length], radix_number);
                self.advance_bytes(2 + digits_length);
                self.push_token(token_kind, token_line);
                return Ok(());
            }
        }
        let whole_length = measure_digits(number_bytes, 10);
        let mut number_length = whole_length;
        let mut is_float = false;
        if number_bytes.get(number_length) == Some(&b'.') {
            let fraction_length = measure_digits(&number_bytes[number_length + 1..], 10);
            if whole_length > 0 || fraction_length > 0 {
                is_float = true;
                number_length += 1 + fraction_length;
            }
        }
        if matches!(number_bytes.get(number_length), Some(b'e' | b'E')) {
            let sign_length = usize::from(matches!(
                number_bytes.get(number_length + 1),
                Some(b'+' | b'-')
            ));
            let exponent_start = (number_length + 1 + sign_length).min(number_bytes.len());
            let exponent_digits = measure_digits(&number_bytes[exponent_start..], 10);
            if exponent_digits > 0 {
                is_float = true;
                number_length += 1 + sign_length + exponent_digits;
            }
        }
        let number_text: String = number_bytes[..number_length]
            .iter()
            .filter(|number_byte| **number_byte != b'_')
            .map(|number_byte| char::from(*number_byte))
            .collect();
        let token_kind = if is_float {
            TokenKind::FloatLiteral(number_text.parse::<f64>().unwrap_or(f64::INFINITY))
        } else if number_text.len() > 1 && number_text.starts_with('0') {
            // `017` is octal: an 8 or a 9 in it is PHP's parse error.
            if number_text.bytes().any(|digit_byte| digit_byte > b'7') {
                return Err(self.create_error(
                    ErrorKind::SyntaxMistake,
                    "Invalid numeric literal".to_string(),
                ));
            }
            find_radix_number(&number_bytes[1..number_length], 8)
        } else {
            match number_text.parse::<i64>() {
                Ok(integer_value) => TokenKind::IntegerLiteral(integer_value),
                Err(_) => {
                    TokenKind::FloatLiteral(number_text.parse::<f64>().unwrap_or(f64::INFINITY))
                }
            }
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
                b'\\' | b'$' | b'"' => Some(escaped_byte),
                _ => None,
            };
            if let Some(simple_byte) = simple_byte {
                body_bytes.push(simple_byte);
                continue;
            }
            // PHP's other escapes are not on the list; anything else is not
            // an escape, and the backslash stays (`"\q"` is `\q`).
            let next_byte = self.source_bytes.get(read_offset).copied();
            let refused_escape = match escaped_byte {
                b'v' | b'e' | b'f' | b'0'..=b'7' => Some(format!("\\{}", escaped_byte as char)),
                b'x' if next_byte.is_some_and(|hex_byte| hex_byte.is_ascii_hexdigit()) => {
                    Some("\\x".to_string())
                }
                b'u' if next_byte == Some(b'{') => Some("\\u{...}".to_string()),
                _ => None,
            };
            if let Some(refused_escape) = refused_escape {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    format!(
                        "the escape \"{refused_escape}\" in a string in double quotes (only \\n, \\t, \\r, \\\\, \\\" and \\$ are)"
                    ),
                ));
            }
            body_bytes.push(b'\\');
            read_offset -= 1;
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

/// The length of the digits in `radix_number` at the start of
/// `number_bytes`, with a `_` between two digits counted (`1_000`; not
/// `1__0` or `1_`).
fn measure_digits(number_bytes: &[u8], radix_number: u32) -> usize {
    let is_digit = |digit_byte: u8| char::from(digit_byte).is_digit(radix_number);
    let mut digits_length = 0;
    while let Some(&digit_byte) = number_bytes.get(digits_length) {
        let is_separator = digit_byte == b'_'
            && digits_length > 0
            && number_bytes
                .get(digits_length + 1)
                .is_some_and(|next_byte| is_digit(*next_byte));
        if !is_digit(digit_byte) && !is_separator {
            break;
        }
        digits_length += 1;
    }
    digits_length
}

/// A whole number written in `radix_number` (2, 8 or 16; `_` between
/// digits): a float past PHP_INT_MAX, worked out as PHP does (a digit
/// at a time, in floats).
fn find_radix_number(digit_bytes: &[u8], radix_number: u32) -> TokenKind {
    let digit_values = digit_bytes
        .iter()
        .filter_map(|digit_byte| char::from(*digit_byte).to_digit(radix_number));
    let mut integer_value: Option<i64> = Some(0);
    for digit_value in digit_values.clone() {
        integer_value = integer_value
            .and_then(|whole_value| whole_value.checked_mul(i64::from(radix_number)))
            .and_then(|whole_value| whole_value.checked_add(i64::from(digit_value)));
    }
    match integer_value {
        Some(integer_value) => TokenKind::IntegerLiteral(integer_value),
        // `zend_bin_strtod` and `zend_oct_strtod` add the digit's
        // character (`value * 8 + c - '0'`), which rounds once more than
        // `zend_hex_strtod`'s `value * 16 + c`.
        None => TokenKind::FloatLiteral(digit_values.fold(0.0, |float_value, digit_value| {
            if radix_number == 16 {
                float_value * 16.0 + f64::from(digit_value)
            } else {
                float_value * f64::from(radix_number) + f64::from(digit_value + u32::from(b'0'))
                    - f64::from(b'0')
            }
        })),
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

    /// Comments are skipped; `?>` still ends a one-line comment and the
    /// tag, as in PHP.
    #[test]
    fn skips_comments_like_php() {
        assert_eq!(
            read_kind_items("<?php 1 // a ?>x\n<?php # b\n2 /* c\n * d */ 3 /**/"),
            vec![
                TokenKind::IntegerLiteral(1),
                TokenKind::CloseTag,
                TokenKind::InlineText(b"x\n".to_vec()),
                TokenKind::IntegerLiteral(2),
                TokenKind::IntegerLiteral(3),
                TokenKind::FileEnd,
            ]
        );
        let line_items: Vec<u32> = read_source_tokens(b"<?php /* a\nb */ 1 // c\n2", "t.php")
            .expect("valid")
            .iter()
            .map(|source_token| source_token.line_number)
            .collect();
        assert_eq!(line_items, vec![2, 3, 3]);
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
                TokenKind::PunctuationMark("+="),
                TokenKind::PunctuationMark("-"),
                TokenKind::VariableName("j".into()),
                TokenKind::PunctuationMark("--"),
                TokenKind::PunctuationMark("-"),
                TokenKind::PunctuationMark("**"),
                TokenKind::PunctuationMark("/"),
                TokenKind::PunctuationMark("%"),
                TokenKind::FileEnd,
            ]
        );
        assert_eq!(
            read_kind_items("<?php <<<<<=<<>>=>>~&&&|^ |>"),
            vec![
                TokenKind::UnknownOperator("<<<"),
                TokenKind::PunctuationMark("<<="),
                TokenKind::PunctuationMark("<<"),
                TokenKind::PunctuationMark(">>="),
                TokenKind::PunctuationMark(">>"),
                TokenKind::PunctuationMark("~"),
                TokenKind::PunctuationMark("&&"),
                TokenKind::PunctuationMark("&"),
                TokenKind::PunctuationMark("|"),
                TokenKind::PunctuationMark("^"),
                TokenKind::UnknownOperator("|>"),
                TokenKind::FileEnd,
            ]
        );
    }

    /// Numbers in hex, binary, octal and with `_` (epic 17, story 2): each value is what
    /// `php -n` 8.5.13 gives for it; what follows a number and isn't part
    /// of it is the next token, as in PHP.
    #[test]
    fn reads_other_number_forms() {
        for (source_text, integer_value) in [
            ("0x1A", 26),
            ("0X1a", 26),
            ("0b101", 5),
            ("0B11", 3),
            ("017", 15),
            ("0o17", 15),
            ("0O17", 15),
            ("0_7", 7),
            ("1_000_000", 1_000_000),
            ("0x7FFF_FFFF", 0x7FFF_FFFF),
            ("0x000000000000000000FF", 255),
            ("0777777777777777777777", i64::MAX),
            ("0x7FFFFFFFFFFFFFFF", i64::MAX),
            ("00", 0),
        ] {
            assert_eq!(
                read_kind_items(&format!("<?php {source_text}")),
                vec![TokenKind::IntegerLiteral(integer_value), TokenKind::FileEnd],
                "{source_text}"
            );
        }
        for (source_text, float_bits) in [
            ("1e3", 1000.0_f64.to_bits()),
            (".5e-3", 0.0005_f64.to_bits()),
            ("1.e3", 1000.0_f64.to_bits()),
            ("1_0.5_0", 10.5_f64.to_bits()),
            ("1e1_0", 1e10_f64.to_bits()),
            ("09.5", 9.5_f64.to_bits()),
            ("07e1", 70.0_f64.to_bits()),
            ("9223372036854775808", (2.0_f64).powi(63).to_bits()),
            // Past PHP_INT_MAX, a digit at a time in floats, as PHP: not
            // the nearest float (1.8446744073709552E+19).
            (
                "0b1111111111111111111111111111111111111111111111111111111111111111",
                0x43EF_FFFF_FFFF_FFFF,
            ),
            ("0xFFFFFFFFFFFFFFFFF", 2.9514790517935283e20_f64.to_bits()),
            ("0x8000000000000000", 9.223372036854776e18_f64.to_bits()),
        ] {
            let token_items = read_kind_items(&format!("<?php {source_text}"));
            let TokenKind::FloatLiteral(float_value) = token_items[0] else {
                panic!("{source_text}: {token_items:?}");
            };
            assert_eq!(float_value.to_bits(), float_bits, "{source_text}");
        }
        for (source_text, next_kind) in [
            ("1abc", TokenKind::NameWord("abc".into())),
            ("0x", TokenKind::NameWord("x".into())),
            ("0o", TokenKind::NameWord("o".into())),
            ("1_", TokenKind::NameWord("_".into())),
            ("1__0", TokenKind::NameWord("__0".into())),
            ("1e", TokenKind::NameWord("e".into())),
        ] {
            assert_eq!(
                read_kind_items(&format!("<?php {source_text}"))[1],
                next_kind
            );
        }
        for refused_number in ["08", "0_9", "0779"] {
            assert_eq!(
                read_error_text(&format!("<?php {refused_number}")),
                "nphp: syntax error: Invalid numeric literal in t.php on line 1"
            );
        }
    }

    /// Each string's bytes are what `php -n` 8.5.13 prints for it.
    #[test]
    fn reads_strings_like_php() {
        for (source_text, php_bytes) in [
            (r"'it\'s \\ \n \q \x41'", &b"it's \\ \\n \\q \\x41"[..]),
            (r#""a\tb\n\r\\\$\"""#, b"a\tb\n\r\\$\""),
            (r#""\q\xg\u$ {}$1 \'""#, b"\\q\\xg\\u$ {}$1 \\'"),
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
        for (refused_escape, shown_escape) in [
            (r"\v", r"\v"),
            (r"\e", r"\e"),
            (r"\f", r"\f"),
            (r"\101", r"\1"),
            (r"\0", r"\0"),
            (r"\x41", r"\x"),
            (r"\u{e9}", r"\u{...}"),
        ] {
            assert_eq!(
                read_error_text(&format!("<?php\n\"a{refused_escape}\"")),
                format!(
                    "nphp: not supported: the escape \"{shown_escape}\" in a string in double quotes (only \\n, \\t, \\r, \\\\, \\\" and \\$ are) in t.php on line 2"
                ),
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
            read_error_text("<?php\n/* x\n"),
            "nphp: syntax error: a comment that is never closed (\"/*\" with no \"*/\") in t.php on line 2"
        );
        assert_eq!(
            read_error_text("<?php\n#[Attribute]"),
            "nphp: not supported: attributes (\"#[\") in t.php on line 2"
        );
        assert_eq!(
            read_error_text("<?php 'abc"),
            "nphp: syntax error: a string in quotes that is never closed in t.php on line 1"
        );
        assert_eq!(
            read_error_text("<?php $ a"),
            "nphp: not supported: a \"$\" that doesn't start a variable's name in t.php on line 1"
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
