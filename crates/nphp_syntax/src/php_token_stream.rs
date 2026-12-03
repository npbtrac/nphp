//! The tokens PHP's `token_get_all()` returns, built on nphp's lexer.
//!
//! nphp's lexer keeps each string literal as one token and lets the
//! parser split its interpolation; PHP's lexer splits it while lexing. This
//! module gives the PHP view: an interpolated string, heredoc or backtick
//! string becomes its quote (or `T_START_HEREDOC`), `T_ENCAPSED_AND_WHITESPACE`
//! text, the tokens of each embedded variable or `{$...}` expression, and
//! its closing quote (or `T_END_HEREDOC`). `&` becomes
//! `T_AMPERSAND_FOLLOWED_BY_VAR_OR_VARARG` or
//! `T_AMPERSAND_NOT_FOLLOWED_BY_VAR_OR_VARARG`, as PHP 8.1 lexes it.

use crate::php_lexer::PhpLexer;
use crate::php_token::{LineIndex, PhpToken, SourceSpan, TokenKind};
use crate::php_version::PhpVersion;

/// One token as `token_get_all()` reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamToken {
    /// PHP's name for it (`T_VARIABLE`); `None` for a token PHP gives as a
    /// plain string (`;`, `"`, `{`).
    pub token_name: Option<&'static str>,
    pub source_span: SourceSpan,
    /// The 1-based line it starts on.
    pub line_number: u32,
}

/// Strings nested in `{$...}` deeper than this aren't split further.
const MAX_SPLIT_DEPTH: u32 = 64;

/// The whole source as `token_get_all()` tokenizes it.
pub fn split_into_stream_tokens(source_code: &[u8]) -> Vec<StreamToken> {
    let mut source_lexer = PhpLexer::new(source_code);
    let mut lexed_items = Vec::new();
    loop {
        let next_token = source_lexer.lex_next_token();
        if next_token.token_kind == TokenKind::Eof {
            break;
        }
        lexed_items.push(next_token);
    }
    let line_index = LineIndex::new(source_code);
    let mut stream_splitter = StreamSplitter {
        source_code,
        line_index: &line_index,
        stream_items: Vec::with_capacity(lexed_items.len()),
    };
    stream_splitter.push_lexed_items(&lexed_items, 0);
    let mut stream_items = stream_splitter.stream_items;
    truncate_after_halt(&mut stream_items, source_code, &line_index);
    stream_items
}

/// php-src's tokenizer takes three more tokens after `__halt_compiler`
/// (whatever they are, trivia aside), then gives the rest of the source
/// as one `T_INLINE_HTML`.
fn truncate_after_halt(
    stream_items: &mut Vec<StreamToken>,
    source_code: &[u8],
    line_index: &LineIndex,
) {
    let Some(halt_index) = stream_items
        .iter()
        .position(|stream_token| stream_token.token_name == Some("T_HALT_COMPILER"))
    else {
        return;
    };
    let mut needed_count = 3;
    let mut cut_index = None;
    for (stream_index, stream_token) in stream_items.iter().enumerate().skip(halt_index + 1) {
        if matches!(
            stream_token.token_name,
            Some("T_WHITESPACE" | "T_OPEN_TAG" | "T_COMMENT" | "T_DOC_COMMENT")
        ) {
            continue;
        }
        needed_count -= 1;
        if needed_count == 0 {
            cut_index = Some(stream_index + 1);
            break;
        }
    }
    let Some(cut_index) = cut_index else {
        return;
    };
    let rest_start = stream_items[cut_index - 1].source_span.end_offset as usize;
    stream_items.truncate(cut_index);
    if rest_start < source_code.len() {
        let (line_number, _) = line_index.find_line_column(rest_start as u32);
        stream_items.push(StreamToken {
            token_name: Some("T_INLINE_HTML"),
            source_span: SourceSpan::new(rest_start, source_code.len()),
            line_number,
        });
    }
}

struct StreamSplitter<'source> {
    source_code: &'source [u8],
    line_index: &'source LineIndex,
    stream_items: Vec<StreamToken>,
}

impl StreamSplitter<'_> {
    fn push_token(
        &mut self,
        token_name: Option<&'static str>,
        start_offset: usize,
        end_offset: usize,
    ) {
        if start_offset >= end_offset {
            return;
        }
        let (line_number, _) = self.line_index.find_line_column(start_offset as u32);
        self.stream_items.push(StreamToken {
            token_name,
            source_span: SourceSpan::new(start_offset, end_offset),
            line_number,
        });
    }

    /// Tokens from nphp's lexer, converted to PHP's.
    fn push_lexed_items(&mut self, lexed_items: &[PhpToken], split_depth: u32) {
        for (token_index, lexed_token) in lexed_items.iter().enumerate() {
            let start_offset = lexed_token.source_span.start_offset as usize;
            let end_offset = lexed_token.source_span.end_offset as usize;
            match lexed_token.token_kind {
                TokenKind::DoubleQuotedString
                | TokenKind::BacktickString
                | TokenKind::Heredoc
                | TokenKind::Nowdoc
                    if split_depth < MAX_SPLIT_DEPTH =>
                {
                    self.push_string_token(lexed_token, split_depth);
                }
                TokenKind::Amp => {
                    let is_followed_by_variable = lexed_items[token_index + 1..]
                        .iter()
                        .find(|next_token| !next_token.token_kind.is_trivia())
                        .is_some_and(|next_token| {
                            matches!(
                                next_token.token_kind,
                                TokenKind::Variable | TokenKind::Ellipsis
                            )
                        });
                    self.push_token(
                        Some(if is_followed_by_variable {
                            "T_AMPERSAND_FOLLOWED_BY_VAR_OR_VARARG"
                        } else {
                            "T_AMPERSAND_NOT_FOLLOWED_BY_VAR_OR_VARARG"
                        }),
                        start_offset,
                        end_offset,
                    );
                }
                TokenKind::Error => {
                    self.push_token(Some("T_BAD_CHARACTER"), start_offset, end_offset)
                }
                TokenKind::IntLiteral
                    if is_overflowing_integer(&self.source_code[start_offset..end_offset]) =>
                {
                    self.push_token(Some("T_DNUMBER"), start_offset, end_offset);
                }
                other_kind => self.push_token(other_kind.get_php_name(), start_offset, end_offset),
            }
        }
    }

    fn push_string_token(&mut self, string_token: &PhpToken, split_depth: u32) {
        let source_code = self.source_code;
        let start_offset = string_token.source_span.start_offset as usize;
        let end_offset = string_token.source_span.end_offset as usize;
        match string_token.token_kind {
            TokenKind::Heredoc | TokenKind::Nowdoc => {
                let header_end = source_code[start_offset..end_offset]
                    .iter()
                    .position(|&source_byte| source_byte == b'\n')
                    .map_or(end_offset, |newline_index| start_offset + newline_index + 1);
                let last_line_start = source_code[header_end..end_offset]
                    .iter()
                    .rposition(|&source_byte| source_byte == b'\n')
                    .map_or(header_end, |newline_index| header_end + newline_index + 1);
                // An unterminated heredoc has no closing marker.
                let label_text = read_heredoc_label(&source_code[start_offset..header_end]);
                let marker_text = source_code[last_line_start..end_offset].trim_ascii_start();
                let marker_start = if !label_text.is_empty() && marker_text.starts_with(label_text)
                {
                    last_line_start
                } else {
                    end_offset
                };
                self.push_token(Some("T_START_HEREDOC"), start_offset, header_end);
                if string_token.token_kind == TokenKind::Nowdoc
                    || !has_interpolation(&source_code[header_end..marker_start])
                {
                    self.push_token(Some("T_ENCAPSED_AND_WHITESPACE"), header_end, marker_start);
                } else {
                    self.push_interpolated_parts(header_end, marker_start, split_depth);
                }
                self.push_token(Some("T_END_HEREDOC"), marker_start, end_offset);
            }
            _ => {
                // `b"..."`: the prefix belongs to the opening quote.
                let quote_end = start_offset
                    + 1
                    + usize::from(matches!(source_code[start_offset], b'b' | b'B'));
                let quote_byte = source_code[quote_end - 1];
                let content_end =
                    if end_offset > quote_end && source_code[end_offset - 1] == quote_byte {
                        end_offset - 1
                    } else {
                        end_offset
                    };
                if string_token.token_kind == TokenKind::DoubleQuotedString
                    && !has_interpolation(&source_code[quote_end..content_end])
                {
                    self.push_token(Some("T_CONSTANT_ENCAPSED_STRING"), start_offset, end_offset);
                    return;
                }
                self.push_token(None, start_offset, quote_end);
                self.push_interpolated_parts(quote_end, content_end, split_depth);
                self.push_token(None, content_end, end_offset);
            }
        }
    }

    /// The text and embedded expressions of an interpolated string's body.
    fn push_interpolated_parts(
        &mut self,
        start_offset: usize,
        end_offset: usize,
        split_depth: u32,
    ) {
        let source_code = self.source_code;
        let mut literal_start = start_offset;
        let mut byte_index = start_offset;
        while byte_index < end_offset {
            let current_byte = source_code[byte_index];
            let next_byte = source_code
                .get(byte_index + 1)
                .copied()
                .filter(|_| byte_index + 1 < end_offset);
            match (current_byte, next_byte) {
                (b'\\', Some(_)) => byte_index += 2,
                (b'$', Some(name_byte)) if is_name_start(name_byte) => {
                    self.push_token(Some("T_ENCAPSED_AND_WHITESPACE"), literal_start, byte_index);
                    byte_index = self.push_simple_variable(byte_index, end_offset);
                    literal_start = byte_index;
                }
                (b'$', Some(b'{')) => {
                    self.push_token(Some("T_ENCAPSED_AND_WHITESPACE"), literal_start, byte_index);
                    self.push_token(
                        Some("T_DOLLAR_OPEN_CURLY_BRACES"),
                        byte_index,
                        byte_index + 2,
                    );
                    let mut code_start = byte_index + 2;
                    let name_end = find_name_end(source_code, code_start, end_offset);
                    if name_end > code_start
                        && matches!(source_code.get(name_end), Some(b'[' | b'}'))
                    {
                        self.push_token(Some("T_STRING_VARNAME"), code_start, name_end);
                        code_start = name_end;
                    }
                    byte_index = self.push_embedded_code(code_start, end_offset, split_depth);
                    literal_start = byte_index;
                }
                (b'{', Some(b'$')) => {
                    self.push_token(Some("T_ENCAPSED_AND_WHITESPACE"), literal_start, byte_index);
                    self.push_token(Some("T_CURLY_OPEN"), byte_index, byte_index + 1);
                    byte_index = self.push_embedded_code(byte_index + 1, end_offset, split_depth);
                    literal_start = byte_index;
                }
                _ => byte_index += 1,
            }
        }
        self.push_token(Some("T_ENCAPSED_AND_WHITESPACE"), literal_start, end_offset);
    }

    /// `$name`, `$name[key]`, `$name->prop` or `$name?->prop` in a string;
    /// returns the position after it.
    fn push_simple_variable(&mut self, start_offset: usize, end_offset: usize) -> usize {
        let source_code = self.source_code;
        let name_end = find_name_end(source_code, start_offset + 1, end_offset);
        self.push_token(Some("T_VARIABLE"), start_offset, name_end);
        let rest_text = &source_code[name_end..end_offset];
        if rest_text.first() == Some(&b'[') {
            self.push_token(None, name_end, name_end + 1);
            let mut key_start = name_end + 1;
            if source_code.get(key_start) == Some(&b'-') && key_start < end_offset {
                self.push_token(None, key_start, key_start + 1);
                key_start += 1;
            }
            let key_end = match source_code.get(key_start).copied() {
                Some(b'$')
                    if key_start + 1 < end_offset && is_name_start(source_code[key_start + 1]) =>
                {
                    let key_end = find_name_end(source_code, key_start + 1, end_offset);
                    self.push_token(Some("T_VARIABLE"), key_start, key_end);
                    key_end
                }
                Some(digit_byte) if digit_byte.is_ascii_digit() => {
                    let key_end = key_start
                        + source_code[key_start..end_offset]
                            .iter()
                            .take_while(|key_byte| {
                                key_byte.is_ascii_alphanumeric() || **key_byte == b'_'
                            })
                            .count();
                    self.push_token(Some("T_NUM_STRING"), key_start, key_end);
                    key_end
                }
                Some(name_byte) if is_name_start(name_byte) => {
                    let key_end = find_name_end(source_code, key_start, end_offset);
                    self.push_token(Some("T_STRING"), key_start, key_end);
                    key_end
                }
                _ => key_start,
            };
            if key_end < end_offset && source_code[key_end] == b']' {
                self.push_token(None, key_end, key_end + 1);
                return key_end + 1;
            }
            return key_end;
        }
        for (arrow_text, arrow_name) in [
            (&b"->"[..], "T_OBJECT_OPERATOR"),
            (&b"?->"[..], "T_NULLSAFE_OBJECT_OPERATOR"),
        ] {
            let property_start = name_end + arrow_text.len();
            if rest_text.starts_with(arrow_text)
                && property_start < end_offset
                && is_name_start(source_code[property_start])
            {
                let property_end = find_name_end(source_code, property_start, end_offset);
                self.push_token(Some(arrow_name), name_end, property_start);
                self.push_token(Some("T_STRING"), property_start, property_end);
                return property_end;
            }
        }
        name_end
    }

    /// PHP code inside `{$...}` or `${...}` up to its closing `}` (pushed
    /// as `}`); returns the position after it.
    fn push_embedded_code(
        &mut self,
        start_offset: usize,
        end_offset: usize,
        split_depth: u32,
    ) -> usize {
        let mut nested_lexer =
            PhpLexer::create_in_php_at(self.source_code, PhpVersion::LATEST_VERSION, start_offset);
        let mut code_items = Vec::new();
        let mut brace_depth = 0u32;
        let close_index = loop {
            let next_token = nested_lexer.lex_next_token();
            let token_end = next_token.source_span.end_offset as usize;
            if next_token.token_kind == TokenKind::Eof || token_end > end_offset {
                break None;
            }
            match next_token.token_kind {
                TokenKind::LBrace => brace_depth += 1,
                TokenKind::RBrace if brace_depth == 0 => {
                    break Some(next_token.source_span.start_offset as usize);
                }
                TokenKind::RBrace => brace_depth -= 1,
                _ => {}
            }
            code_items.push(next_token);
        };
        self.push_lexed_items(&code_items, split_depth + 1);
        match close_index {
            Some(close_index) => {
                self.push_token(None, close_index, close_index + 1);
                close_index + 1
            }
            None => code_items.last().map_or(start_offset, |last_token| {
                last_token.source_span.end_offset as usize
            }),
        }
    }
}

/// The label of a heredoc's header (`<<<"EOT"\n` gives `EOT`).
fn read_heredoc_label(header_text: &[u8]) -> &[u8] {
    let label_text = header_text
        .strip_prefix(b"<<<")
        .unwrap_or(header_text)
        .trim_ascii();
    let label_text = label_text
        .strip_prefix(b"'")
        .or_else(|| label_text.strip_prefix(b"\""))
        .unwrap_or(label_text);
    let label_end = label_text
        .iter()
        .take_while(|label_byte| {
            label_byte.is_ascii_alphanumeric() || **label_byte == b'_' || **label_byte >= 0x80
        })
        .count();
    &label_text[..label_end]
}

/// Whether an integer literal is too large for an int (PHP then lexes it
/// as a float).
fn is_overflowing_integer(literal_text: &[u8]) -> bool {
    let digit_text: Vec<u8> = literal_text
        .iter()
        .copied()
        .filter(|digit_byte| *digit_byte != b'_')
        .collect();
    let lower_text = digit_text.to_ascii_lowercase();
    let (radix_value, digit_slice) = if let Some(hex_digits) = lower_text.strip_prefix(b"0x") {
        (16, hex_digits)
    } else if let Some(binary_digits) = lower_text.strip_prefix(b"0b") {
        (2, binary_digits)
    } else if let Some(octal_digits) = lower_text.strip_prefix(b"0o") {
        (8, octal_digits)
    } else if lower_text.len() > 1 && lower_text[0] == b'0' {
        (8, &lower_text[1..])
    } else {
        (10, &lower_text[..])
    };
    let Ok(digit_str) = std::str::from_utf8(digit_slice) else {
        return false;
    };
    !digit_str.is_empty()
        && i64::from_str_radix(digit_str, radix_value).is_err()
        && digit_str
            .bytes()
            .all(|digit_byte| (digit_byte as char).is_digit(radix_value))
}

fn is_name_start(name_byte: u8) -> bool {
    name_byte.is_ascii_alphabetic() || name_byte == b'_' || name_byte >= 0x80
}

fn find_name_end(source_code: &[u8], start_offset: usize, end_offset: usize) -> usize {
    start_offset
        + source_code[start_offset..end_offset]
            .iter()
            .take_while(|name_byte| {
                name_byte.is_ascii_alphanumeric() || **name_byte == b'_' || **name_byte >= 0x80
            })
            .count()
}

/// Whether a string body has `$name`, `${` or `{$` outside an escape.
fn has_interpolation(body_text: &[u8]) -> bool {
    let mut byte_index = 0;
    while byte_index < body_text.len() {
        match (
            body_text[byte_index],
            body_text.get(byte_index + 1).copied(),
        ) {
            (b'\\', Some(_)) => byte_index += 2,
            (b'$', Some(next_byte)) if is_name_start(next_byte) || next_byte == b'{' => {
                return true;
            }
            (b'{', Some(b'$')) => return true,
            _ => byte_index += 1,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each token as `name:text` (`'text'` for a one-character token).
    fn describe_stream(source_code: &[u8]) -> Vec<String> {
        split_into_stream_tokens(source_code)
            .iter()
            .map(|stream_token| {
                let token_text = String::from_utf8_lossy(
                    &source_code[stream_token.source_span.get_byte_range()],
                );
                match stream_token.token_name {
                    Some(token_name) => format!("{token_name}:{token_text}"),
                    None => format!("'{token_text}'"),
                }
            })
            .collect()
    }

    #[test]
    fn check_interpolated_string_split() {
        assert_eq!(
            describe_stream(b"<?php \"a $b[0] {$c->d} ${e}\";"),
            [
                "T_OPEN_TAG:<?php ",
                "'\"'",
                "T_ENCAPSED_AND_WHITESPACE:a ",
                "T_VARIABLE:$b",
                "'['",
                "T_NUM_STRING:0",
                "']'",
                "T_ENCAPSED_AND_WHITESPACE: ",
                "T_CURLY_OPEN:{",
                "T_VARIABLE:$c",
                "T_OBJECT_OPERATOR:->",
                "T_STRING:d",
                "'}'",
                "T_ENCAPSED_AND_WHITESPACE: ",
                "T_DOLLAR_OPEN_CURLY_BRACES:${",
                "T_STRING_VARNAME:e",
                "'}'",
                "'\"'",
                "';'",
            ]
        );
        assert_eq!(
            describe_stream(b"<?php \"plain \\$x\";"),
            [
                "T_OPEN_TAG:<?php ",
                "T_CONSTANT_ENCAPSED_STRING:\"plain \\$x\"",
                "';'"
            ]
        );
    }

    #[test]
    fn check_heredoc_and_ampersand() {
        assert_eq!(
            describe_stream(b"<?php <<<EOT\n  x $y\n  EOT;\n$a = &$b & $c;"),
            [
                "T_OPEN_TAG:<?php ",
                "T_START_HEREDOC:<<<EOT\n",
                "T_ENCAPSED_AND_WHITESPACE:  x ",
                "T_VARIABLE:$y",
                "T_ENCAPSED_AND_WHITESPACE:\n",
                "T_END_HEREDOC:  EOT",
                "';'",
                "T_WHITESPACE:\n",
                "T_VARIABLE:$a",
                "T_WHITESPACE: ",
                "'='",
                "T_WHITESPACE: ",
                "T_AMPERSAND_FOLLOWED_BY_VAR_OR_VARARG:&",
                "T_VARIABLE:$b",
                "T_WHITESPACE: ",
                "T_AMPERSAND_FOLLOWED_BY_VAR_OR_VARARG:&",
                "T_WHITESPACE: ",
                "T_VARIABLE:$c",
                "';'",
            ]
        );
    }

    #[test]
    fn check_halt_compiler_rest() {
        assert_eq!(
            describe_stream(b"<?php __halt_compiler();data"),
            [
                "T_OPEN_TAG:<?php ",
                "T_HALT_COMPILER:__halt_compiler",
                "'('",
                "')'",
                "';'",
                "T_INLINE_HTML:data",
            ]
        );
    }
}
