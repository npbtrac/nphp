//! String literals: escape sequences and interpolation.
//!
//! The lexer returns each string as one token; here it is split into
//! literal text and embedded expressions:
//!
//! - `"Hi $name"`, `"$user[id]"`, `"$obj->prop"`: simple syntax
//! - `"{$user['name']}"`, `"{$obj->get()}"`: any expression after `{$`
//! - `"${name}"`, `"${expr}"`: dollar-brace syntax (deprecated, still valid)
//!
//! Heredocs also remove the closing marker's indentation from every line.

use super::PhpParser;
use crate::php_lexer::PhpLexer;
use crate::php_token::{PhpToken, SourceSpan, TokenKind};
use crate::syntax_tree::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum QuoteKind {
    Double,
    Backtick,
    Heredoc,
}

impl PhpParser<'_> {
    pub(super) fn parse_string_literal(&mut self, string_token: PhpToken) -> ExprKind {
        let token_text = self.get_token_text(string_token);
        // Skip the legacy binary-string prefix: b'...', b"...".
        let prefix_len = usize::from(matches!(token_text[0], b'b' | b'B'));
        let token_text = &token_text[prefix_len..];
        let start_offset = string_token.source_span.start_offset as usize + prefix_len;
        let end_offset = string_token.source_span.end_offset as usize;
        match string_token.token_kind {
            TokenKind::SingleQuotedString => {
                let content_end = if token_text.len() > 1 && token_text.ends_with(b"'") {
                    end_offset - 1
                } else {
                    end_offset
                };
                ExprKind::String(ByteString(unescape_single_quoted(
                    &self.source_code[start_offset + 1..content_end],
                )))
            }
            TokenKind::DoubleQuotedString | TokenKind::BacktickString => {
                let quote_byte = token_text[0];
                let content_end = if token_text.len() > 1 && token_text.ends_with(&[quote_byte]) {
                    end_offset - 1
                } else {
                    end_offset
                };
                let quote_kind = if quote_byte == b'`' {
                    QuoteKind::Backtick
                } else {
                    QuoteKind::Double
                };
                let part_items =
                    self.interpolate_part_items(start_offset + 1, content_end, quote_kind, 0);
                if quote_kind == QuoteKind::Backtick {
                    ExprKind::ShellExec(part_items)
                } else {
                    convert_part_items_to_expr(part_items)
                }
            }
            TokenKind::Heredoc | TokenKind::Nowdoc => self.parse_heredoc(string_token),
            _ => unreachable!("not a string token"),
        }
    }

    fn parse_heredoc(&mut self, heredoc_token: PhpToken) -> ExprKind {
        let source_text = self.source_code;
        let start_offset = heredoc_token.source_span.start_offset as usize;
        let end_offset = heredoc_token.source_span.end_offset as usize;
        // Header: `<<<` spaces, optional quote, label, optional quote, newline.
        let header_len = source_text[start_offset..end_offset]
            .iter()
            .position(|&source_byte| source_byte == b'\n')
            .map_or(end_offset - start_offset, |newline_index| newline_index + 1);
        let body_start = start_offset + header_len;
        // The closing marker is the last line; its leading whitespace is the
        // indentation to remove from every body line.
        let last_line_start = source_text[body_start..end_offset]
            .iter()
            .rposition(|&source_byte| source_byte == b'\n')
            .map_or(body_start, |newline_index| body_start + newline_index + 1);
        let indent_text: Vec<u8> = source_text[last_line_start..end_offset]
            .iter()
            .copied()
            .take_while(|indent_byte| matches!(indent_byte, b' ' | b'\t'))
            .collect();
        let indent_width = indent_text.len();
        if indent_text.contains(&b' ') && indent_text.contains(&b'\t') {
            self.report_error(
                SourceSpan::new(last_line_start, last_line_start + indent_width),
                "invalid indentation: tabs and spaces cannot be mixed",
            );
        }
        self.is_tab_indent = indent_text.first() == Some(&b'\t');
        // The newline before the closing marker is not part of the string.
        let mut body_end = last_line_start.saturating_sub(1).max(body_start);
        if body_end > body_start && source_text[body_end - 1] == b'\r' {
            body_end -= 1;
        }
        if last_line_start == body_start {
            body_end = body_start; // Empty heredoc.
        }

        if heredoc_token.token_kind == TokenKind::Nowdoc {
            let mut output_text = Vec::new();
            let mut at_line_start = true;
            let mut byte_index = body_start;
            while byte_index < body_end {
                if at_line_start {
                    byte_index = self.skip_indent(byte_index, body_end, indent_width);
                    at_line_start = false;
                    continue;
                }
                output_text.push(source_text[byte_index]);
                at_line_start = source_text[byte_index] == b'\n';
                byte_index += 1;
            }
            return ExprKind::String(ByteString(output_text));
        }
        convert_part_items_to_expr(self.interpolate_part_items(
            body_start,
            body_end,
            QuoteKind::Heredoc,
            indent_width,
        ))
    }

    /// Skips up to `indent_width` spaces/tabs at a line start, reporting lines
    /// that are indented less than the closing marker.
    fn skip_indent(
        &mut self,
        mut byte_index: usize,
        end_offset: usize,
        indent_width: usize,
    ) -> usize {
        let line_start = byte_index;
        let expected_byte = if self.is_tab_indent { b'\t' } else { b' ' };
        while byte_index < end_offset
            && byte_index - line_start < indent_width
            && matches!(self.source_code[byte_index], b' ' | b'\t')
        {
            if self.source_code[byte_index] != expected_byte {
                self.report_error(
                    SourceSpan::new(byte_index, byte_index + 1),
                    "invalid indentation: tabs and spaces cannot be mixed",
                );
            }
            byte_index += 1;
        }
        if byte_index - line_start < indent_width
            && byte_index < end_offset
            && self.source_code[byte_index] != b'\n'
            && self.source_code[byte_index] != b'\r'
        {
            self.report_error(
                SourceSpan::new(line_start, byte_index),
                "invalid body indentation level: expecting an indentation level of at least the closing marker's",
            );
        }
        byte_index
    }

    /// Splits `source_text[start_offset..end_offset]` into literal text and embedded expressions.
    fn interpolate_part_items(
        &mut self,
        start_offset: usize,
        end_offset: usize,
        quote_kind: QuoteKind,
        indent_width: usize,
    ) -> Vec<StringPart> {
        let source_text = self.source_code;
        let mut part_items = Vec::new();
        let mut literal_text = Vec::new();
        let mut byte_index = start_offset;
        let mut at_line_start = quote_kind == QuoteKind::Heredoc;
        while byte_index < end_offset {
            if at_line_start {
                at_line_start = false;
                if indent_width > 0 {
                    byte_index = self.skip_indent(byte_index, end_offset, indent_width);
                    continue;
                }
            }
            let current_byte = source_text[byte_index];
            match (
                current_byte,
                source_text
                    .get(byte_index + 1)
                    .copied()
                    .filter(|_| byte_index + 1 < end_offset),
            ) {
                (b'\\', Some(_)) => {
                    byte_index =
                        self.decode_escape(byte_index, end_offset, quote_kind, &mut literal_text);
                }
                (b'$', Some(next_byte)) if is_ident_start(next_byte) => {
                    flush_literal(&mut part_items, &mut literal_text);
                    let (part_expr, next_index) =
                        self.parse_simple_interpolation(byte_index, end_offset);
                    part_items.push(StringPart::Expr(part_expr));
                    byte_index = next_index;
                }
                (b'$', Some(b'{')) => {
                    flush_literal(&mut part_items, &mut literal_text);
                    let (part_expr, next_index) = self.parse_dollar_brace(byte_index, end_offset);
                    part_items.push(StringPart::Expr(part_expr));
                    byte_index = next_index;
                }
                (b'{', Some(b'$')) => {
                    flush_literal(&mut part_items, &mut literal_text);
                    let (token_items, close_index) =
                        self.collect_braced_token_items(byte_index, end_offset);
                    let part_expr =
                        self.parse_sub_expr(token_items, SourceSpan::new(byte_index, close_index));
                    part_items.push(StringPart::Expr(part_expr));
                    byte_index = close_index;
                }
                _ => {
                    literal_text.push(current_byte);
                    at_line_start = current_byte == b'\n';
                    byte_index += 1;
                }
            }
        }
        flush_literal(&mut part_items, &mut literal_text);
        part_items
    }

    /// Decodes the escape sequence at `source_text[byte_index]` (a
    /// backslash) into `output_text` and returns the position after it.
    fn decode_escape(
        &mut self,
        byte_index: usize,
        end_offset: usize,
        quote_kind: QuoteKind,
        output_text: &mut Vec<u8>,
    ) -> usize {
        let source_text = self.source_code;
        let escape_byte = source_text[byte_index + 1];
        let simple_byte = match escape_byte {
            b'n' => Some(b'\n'),
            b't' => Some(b'\t'),
            b'r' => Some(b'\r'),
            b'v' => Some(0x0b),
            b'e' => Some(0x1b),
            b'f' => Some(0x0c),
            b'\\' => Some(b'\\'),
            b'$' => Some(b'$'),
            b'"' if quote_kind == QuoteKind::Double => Some(b'"'),
            b'`' if quote_kind == QuoteKind::Backtick => Some(b'`'),
            _ => None,
        };
        if let Some(decoded_byte) = simple_byte {
            output_text.push(decoded_byte);
            return byte_index + 2;
        }
        let count_digit_run =
            |from_index: usize, max_len: usize, is_digit_byte: fn(&u8) -> bool| {
                source_text[from_index..end_offset.min(from_index + max_len)]
                    .iter()
                    .take_while(|digit_byte| is_digit_byte(digit_byte))
                    .count()
            };
        match escape_byte {
            b'0'..=b'7' => {
                let digit_count = count_digit_run(byte_index + 1, 3, |digit_byte| {
                    matches!(digit_byte, b'0'..=b'7')
                });
                let digit_text =
                    std::str::from_utf8(&source_text[byte_index + 1..byte_index + 1 + digit_count])
                        .unwrap();
                // Values over \\377 wrap around; PHP only warns about it.
                let octal_value = u32::from_str_radix(digit_text, 8).unwrap();
                output_text.push(octal_value as u8);
                byte_index + 1 + digit_count
            }
            b'x' | b'X' if count_digit_run(byte_index + 2, 2, u8::is_ascii_hexdigit) > 0 => {
                let digit_count = count_digit_run(byte_index + 2, 2, u8::is_ascii_hexdigit);
                let digit_text =
                    std::str::from_utf8(&source_text[byte_index + 2..byte_index + 2 + digit_count])
                        .unwrap();
                output_text.push(u8::from_str_radix(digit_text, 16).unwrap());
                byte_index + 2 + digit_count
            }
            b'u' if source_text.get(byte_index + 2) == Some(&b'{') => {
                let close_position = source_text[byte_index + 3..end_offset]
                    .iter()
                    .position(|&source_byte| source_byte == b'}')
                    .map(|brace_offset| byte_index + 3 + brace_offset);
                let Some(close_index) = close_position else {
                    self.report_error(
                        SourceSpan::new(byte_index, end_offset),
                        "invalid UTF-8 codepoint escape sequence: missing '}'",
                    );
                    return end_offset;
                };
                let hex_text =
                    std::str::from_utf8(&source_text[byte_index + 3..close_index]).unwrap_or("");
                // PHP encodes any code point up to U+10FFFF, surrogates
                // included ("\u{d800}" is the bytes ED A0 80).
                let code_point = u32::from_str_radix(hex_text, 16).ok().filter(|code_point| {
                    *code_point <= 0x10FFFF
                        && hex_text
                            .bytes()
                            .all(|hex_byte| hex_byte.is_ascii_hexdigit())
                });
                match code_point {
                    Some(code_point) => encode_code_point(code_point, output_text),
                    None => self.report_error(
                        SourceSpan::new(byte_index, close_index + 1),
                        "invalid UTF-8 codepoint escape sequence",
                    ),
                }
                close_index + 1
            }
            _ => {
                // Not an escape: the backslash stays.
                output_text.push(b'\\');
                output_text.push(escape_byte);
                byte_index + 2
            }
        }
    }

    /// `$name`, optionally followed by one `[key]` or `->prop` / `?->prop`.
    fn parse_simple_interpolation(
        &mut self,
        start_offset: usize,
        end_offset: usize,
    ) -> (ExprNode, usize) {
        let source_text = self.source_code;
        let mut byte_index = start_offset + 1;
        while byte_index < end_offset && is_ident_continue(source_text[byte_index]) {
            byte_index += 1;
        }
        let var_expr = ExprNode {
            expr_kind: ExprKind::Variable(ByteString::from(
                &source_text[start_offset + 1..byte_index],
            )),
            source_span: SourceSpan::new(start_offset, byte_index),
        };

        // `$a[key]`
        if byte_index < end_offset && source_text[byte_index] == b'[' {
            if let Some((index_expr, next_index)) =
                self.parse_simple_offset(byte_index + 1, end_offset)
            {
                let dim_span = SourceSpan::new(start_offset, next_index);
                let dim_kind = ExprKind::ArrayDim {
                    array_expr: Box::new(var_expr),
                    index_expr: Some(Box::new(index_expr)),
                };
                return (
                    ExprNode {
                        expr_kind: dim_kind,
                        source_span: dim_span,
                    },
                    next_index,
                );
            }
            return (var_expr, byte_index);
        }

        // `$a->b` or `$a?->b`
        let arrow_match = if source_text[byte_index..end_offset].starts_with(b"->") {
            Some((2, false))
        } else if source_text[byte_index..end_offset].starts_with(b"?->") {
            Some((3, true))
        } else {
            None
        };
        if let Some((arrow_len, is_nullsafe)) = arrow_match {
            let name_start = byte_index + arrow_len;
            if name_start < end_offset && is_ident_start(source_text[name_start]) {
                let mut name_end = name_start;
                while name_end < end_offset && is_ident_continue(source_text[name_end]) {
                    name_end += 1;
                }
                let property_name = MemberName::Ident(IdentNode {
                    name_text: ByteString::from(&source_text[name_start..name_end]),
                    source_span: SourceSpan::new(name_start, name_end),
                });
                let fetch_kind = ExprKind::PropertyFetch {
                    object_expr: Box::new(var_expr),
                    property_name,
                    is_nullsafe,
                };
                return (
                    ExprNode {
                        expr_kind: fetch_kind,
                        source_span: SourceSpan::new(start_offset, name_end),
                    },
                    name_end,
                );
            }
        }
        (var_expr, byte_index)
    }

    /// The key inside `"$a[...]"`: a bare word (string key), a number, or a
    /// variable. Returns the key and the position after `]`.
    fn parse_simple_offset(
        &mut self,
        start_offset: usize,
        end_offset: usize,
    ) -> Option<(ExprNode, usize)> {
        let source_text = self.source_code;
        let close_index = start_offset
            + source_text[start_offset..end_offset]
                .iter()
                .position(|&source_byte| source_byte == b']')?;
        let offset_text = &source_text[start_offset..close_index];
        let offset_span = SourceSpan::new(start_offset, close_index);
        let number_text = offset_text.strip_prefix(b"-").unwrap_or(offset_text);
        let offset_kind = if let Some(var_name) = offset_text.strip_prefix(b"$") {
            if var_name.is_empty()
                || !is_ident_start(var_name[0])
                || !var_name
                    .iter()
                    .all(|&name_byte| is_ident_continue(name_byte))
            {
                return None;
            }
            ExprKind::Variable(ByteString::from(var_name))
        } else if is_number_literal(number_text) {
            // Like PHP: a canonical decimal integer that fits is an int key
            // ("$a[12]", "$a[-1]"); anything else ("$a[012]", "$a[0x1]",
            // "$a[-0]", "$a[1_0]", or overflow) is a string key.
            let offset_str = std::str::from_utf8(offset_text).unwrap();
            let is_canonical = number_text == b"0"
                || (number_text[0] != b'0' && number_text.iter().all(u8::is_ascii_digit));
            match offset_str.parse::<i64>() {
                Ok(int_value) if is_canonical && offset_str != "-0" => ExprKind::Int(int_value),
                _ => ExprKind::String(ByteString::from(offset_text)),
            }
        } else if !offset_text.is_empty()
            && is_ident_start(offset_text[0])
            && offset_text
                .iter()
                .all(|&text_byte| is_ident_continue(text_byte))
        {
            ExprKind::String(ByteString::from(offset_text))
        } else {
            self.report_error(
                offset_span,
                "syntax error in string offset: expected a name, number or variable",
            );
            ExprKind::Error
        };
        Some((
            ExprNode {
                expr_kind: offset_kind,
                source_span: offset_span,
            },
            close_index + 1,
        ))
    }

    /// `${name}`, `${name[expr]}` or `${expr}`.
    fn parse_dollar_brace(&mut self, start_offset: usize, end_offset: usize) -> (ExprNode, usize) {
        let (token_items, close_index) =
            self.collect_braced_token_items(start_offset + 1, end_offset);
        let brace_span = SourceSpan::new(start_offset, close_index);
        // Like PHP's lexer, any word followed by `}` or `[` is a variable
        // name here, even a keyword: `"${var}"`, `"${list[0]}"`.
        let simple_name = token_items
            .first()
            .filter(|first_token| {
                (first_token.token_kind == TokenKind::Identifier
                    || first_token.token_kind.is_keyword())
                    && self
                        .get_token_text(**first_token)
                        .iter()
                        .all(|&name_byte| is_ident_continue(name_byte))
            })
            .copied();
        let result_expr = match (
            simple_name,
            token_items
                .get(1)
                .map(|second_token| second_token.token_kind),
        ) {
            // `${name}` is the variable $name.
            (Some(name_token), Some(TokenKind::Eof)) => ExprNode {
                expr_kind: ExprKind::Variable(ByteString::from(self.get_token_text(name_token))),
                source_span: brace_span,
            },
            // `${name[expr]}` is $name[expr].
            (Some(name_token), Some(TokenKind::LBracket)) => {
                let var_expr = ExprNode {
                    expr_kind: ExprKind::Variable(ByteString::from(
                        self.get_token_text(name_token),
                    )),
                    source_span: name_token.source_span,
                };
                let rest_token_items = token_items[2..].to_vec();
                let mut index_token_items = rest_token_items;
                // Drop the final `]` before Eof.
                let eof_token = index_token_items.pop().unwrap();
                if index_token_items
                    .last()
                    .map(|last_token| last_token.token_kind)
                    == Some(TokenKind::RBracket)
                {
                    index_token_items.pop();
                } else {
                    self.report_error(
                        brace_span,
                        "syntax error: expected ']' in string interpolation",
                    );
                }
                index_token_items.push(eof_token);
                let index_expr = self.parse_sub_expr(index_token_items, brace_span);
                ExprNode {
                    expr_kind: ExprKind::ArrayDim {
                        array_expr: Box::new(var_expr),
                        index_expr: Some(Box::new(index_expr)),
                    },
                    source_span: brace_span,
                }
            }
            _ => {
                let inner_expr = self.parse_sub_expr(token_items, brace_span);
                ExprNode {
                    expr_kind: ExprKind::VariableVariable(Box::new(inner_expr)),
                    source_span: brace_span,
                }
            }
        };
        (result_expr, close_index)
    }

    /// Lexes PHP code starting after the `{` at `brace_offset` up to its matching
    /// `}`. Returns the inner tokens (ending in `Eof`) and the position
    /// after the `}`.
    fn collect_braced_token_items(
        &mut self,
        brace_offset: usize,
        end_offset: usize,
    ) -> (Vec<PhpToken>, usize) {
        let mut inner_lexer =
            PhpLexer::create_in_php_at(self.source_code, self.php_version, brace_offset + 1);
        let mut token_items = Vec::new();
        let mut brace_depth = 1;
        loop {
            let lexed_token = inner_lexer.lex_next_token();
            if lexed_token.source_span.start_offset as usize >= end_offset
                || lexed_token.token_kind == TokenKind::Eof
            {
                self.report_error(
                    SourceSpan::new(brace_offset, end_offset),
                    "syntax error: unclosed '{' in string",
                );
                token_items.push(PhpToken::new(
                    TokenKind::Eof,
                    SourceSpan::new(end_offset, end_offset),
                ));
                return (token_items, end_offset);
            }
            match lexed_token.token_kind {
                TokenKind::Whitespace
                | TokenKind::LineComment
                | TokenKind::BlockComment
                | TokenKind::DocComment => continue,
                TokenKind::LBrace => brace_depth += 1,
                TokenKind::RBrace => {
                    brace_depth -= 1;
                    if brace_depth == 0 {
                        token_items.push(PhpToken::new(
                            TokenKind::Eof,
                            SourceSpan::new(
                                lexed_token.source_span.start_offset as usize,
                                lexed_token.source_span.start_offset as usize,
                            ),
                        ));
                        return (token_items, lexed_token.source_span.end_offset as usize);
                    }
                }
                _ => {}
            }
            token_items.push(lexed_token);
        }
    }

    /// Parses one expression from `token_items` (ending in `Eof`).
    fn parse_sub_expr(&mut self, token_items: Vec<PhpToken>, error_span: SourceSpan) -> ExprNode {
        let doc_comment_items = vec![None; token_items.len()];
        let mut sub_parser = PhpParser::create_from_token_items(
            self.source_code,
            self.php_version,
            token_items,
            doc_comment_items,
        );
        sub_parser.nesting_depth = self.nesting_depth;
        let sub_expr = if sub_parser.is_at_kind(TokenKind::Eof) {
            sub_parser.report_error(
                error_span,
                "syntax error: empty expression in string interpolation",
            );
            ExprNode {
                expr_kind: ExprKind::Error,
                source_span: error_span,
            }
        } else {
            sub_parser.parse_expr()
        };
        if !sub_parser.is_at_kind(TokenKind::Eof) {
            sub_parser.report_expected("'}' to end the interpolated expression");
        }
        self.error_items.append(&mut sub_parser.error_items);
        sub_expr
    }
}

fn flush_literal(part_items: &mut Vec<StringPart>, literal_text: &mut Vec<u8>) {
    if !literal_text.is_empty() {
        part_items.push(StringPart::Literal(ByteString(std::mem::take(
            literal_text,
        ))));
    }
}

/// A string with no interpolation becomes a plain `String`.
fn convert_part_items_to_expr(mut part_items: Vec<StringPart>) -> ExprKind {
    match part_items.len() {
        0 => ExprKind::String(ByteString::default()),
        1 if matches!(part_items[0], StringPart::Literal(_)) => match part_items.pop() {
            Some(StringPart::Literal(literal_text)) => ExprKind::String(literal_text),
            _ => unreachable!(),
        },
        _ => ExprKind::Interpolated(part_items),
    }
}

/// Single-quoted strings only understand `\'` and `\\`.
fn unescape_single_quoted(raw_text: &[u8]) -> Vec<u8> {
    let mut output_text = Vec::with_capacity(raw_text.len());
    let mut byte_index = 0;
    while byte_index < raw_text.len() {
        if raw_text[byte_index] == b'\\'
            && matches!(raw_text.get(byte_index + 1), Some(b'\\' | b'\''))
        {
            output_text.push(raw_text[byte_index + 1]);
            byte_index += 2;
        } else {
            output_text.push(raw_text[byte_index]);
            byte_index += 1;
        }
    }
    output_text
}

/// A PHP integer literal: decimal, `0x`, `0b`, `0o` or legacy octal, with
/// `_` only between digits.
fn is_number_literal(literal_text: &[u8]) -> bool {
    let lower_text = literal_text.to_ascii_lowercase();
    let (digit_text, is_digit_byte): (&[u8], fn(&u8) -> bool) = match lower_text.as_slice() {
        [b'0', b'x', rest_text @ ..] => (rest_text, u8::is_ascii_hexdigit),
        [b'0', b'b', rest_text @ ..] => (rest_text, |digit_byte| matches!(digit_byte, b'0' | b'1')),
        [b'0', b'o', rest_text @ ..] => (rest_text, |digit_byte| matches!(digit_byte, b'0'..=b'7')),
        _ => (&lower_text, u8::is_ascii_digit),
    };
    !digit_text.is_empty()
        && digit_text
            .split(|&text_byte| text_byte == b'_')
            .all(|digit_group| !digit_group.is_empty() && digit_group.iter().all(is_digit_byte))
}

fn is_ident_start(source_byte: u8) -> bool {
    source_byte.is_ascii_alphabetic() || source_byte == b'_' || source_byte >= 0x80
}

fn is_ident_continue(source_byte: u8) -> bool {
    is_ident_start(source_byte) || source_byte.is_ascii_digit()
}

/// The UTF-8 bytes of a code point, as PHP's scanner writes them for
/// `"\u{...}"`: surrogates too, which `char` can't hold.
fn encode_code_point(code_point: u32, output_text: &mut Vec<u8>) {
    if code_point < 0x80 {
        output_text.push(code_point as u8);
    } else if code_point < 0x800 {
        output_text.extend_from_slice(&[
            0xC0 | (code_point >> 6) as u8,
            0x80 | (code_point & 0x3F) as u8,
        ]);
    } else if code_point < 0x10000 {
        output_text.extend_from_slice(&[
            0xE0 | (code_point >> 12) as u8,
            0x80 | ((code_point >> 6) & 0x3F) as u8,
            0x80 | (code_point & 0x3F) as u8,
        ]);
    } else {
        output_text.extend_from_slice(&[
            0xF0 | (code_point >> 18) as u8,
            0x80 | ((code_point >> 12) & 0x3F) as u8,
            0x80 | ((code_point >> 6) & 0x3F) as u8,
            0x80 | (code_point & 0x3F) as u8,
        ]);
    }
}
