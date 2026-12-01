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
use crate::php_token::{PhpToken, SourceSpan, TokenKind as T};
use crate::syntax_tree::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum QuoteKind {
    Double,
    Backtick,
    Heredoc,
}

impl PhpParser<'_> {
    pub(super) fn parse_string_literal(&mut self, token: PhpToken) -> ExprKind {
        let text = self.get_token_text(token);
        // Skip the legacy binary-string prefix: b'...', b"...".
        let prefix = usize::from(matches!(text[0], b'b' | b'B'));
        let text = &text[prefix..];
        let start = token.source_span.start_offset as usize + prefix;
        let end = token.source_span.end_offset as usize;
        match token.token_kind {
            T::SingleQuotedString => {
                let content_end = if text.len() > 1 && text.ends_with(b"'") {
                    end - 1
                } else {
                    end
                };
                ExprKind::String(ByteString(unescape_single_quoted(
                    &self.source_bytes[start + 1..content_end],
                )))
            }
            T::DoubleQuotedString | T::BacktickString => {
                let quote = text[0];
                let content_end = if text.len() > 1 && text.ends_with(&[quote]) {
                    end - 1
                } else {
                    end
                };
                let mode = if quote == b'`' {
                    QuoteKind::Backtick
                } else {
                    QuoteKind::Double
                };
                let parts = self.interpolate_part_items(start + 1, content_end, mode, 0);
                if mode == QuoteKind::Backtick {
                    ExprKind::ShellExec(parts)
                } else {
                    convert_part_items_to_expr(parts)
                }
            }
            T::Heredoc | T::Nowdoc => self.parse_heredoc(token),
            _ => unreachable!("not a string token"),
        }
    }

    fn parse_heredoc(&mut self, token: PhpToken) -> ExprKind {
        let src = self.source_bytes;
        let start = token.source_span.start_offset as usize;
        let end = token.source_span.end_offset as usize;
        // Header: `<<<` spaces, optional quote, label, optional quote, newline.
        let header_len = src[start..end]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(end - start, |i| i + 1);
        let body_start = start + header_len;
        // The closing marker is the last line; its leading whitespace is the
        // indentation to remove from every body line.
        let last_line_start = src[body_start..end]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(body_start, |i| body_start + i + 1);
        let indent_bytes: Vec<u8> = src[last_line_start..end]
            .iter()
            .copied()
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .collect();
        let indent = indent_bytes.len();
        if indent_bytes.contains(&b' ') && indent_bytes.contains(&b'\t') {
            self.report_error(
                SourceSpan::new(last_line_start, last_line_start + indent),
                "invalid indentation: tabs and spaces cannot be mixed",
            );
        }
        self.indent_uses_tabs = indent_bytes.first() == Some(&b'\t');
        // The newline before the closing marker is not part of the string.
        let mut body_end = last_line_start.saturating_sub(1).max(body_start);
        if body_end > body_start && src[body_end - 1] == b'\r' {
            body_end -= 1;
        }
        if last_line_start == body_start {
            body_end = body_start; // Empty heredoc.
        }

        if token.token_kind == T::Nowdoc {
            let mut out = Vec::new();
            let mut at_line_start = true;
            let mut i = body_start;
            while i < body_end {
                if at_line_start {
                    i = self.skip_indent(i, body_end, indent);
                    at_line_start = false;
                    continue;
                }
                out.push(src[i]);
                at_line_start = src[i] == b'\n';
                i += 1;
            }
            return ExprKind::String(ByteString(out));
        }
        convert_part_items_to_expr(self.interpolate_part_items(
            body_start,
            body_end,
            QuoteKind::Heredoc,
            indent,
        ))
    }

    /// Skips up to `indent` spaces/tabs at a line start, reporting lines
    /// that are indented less than the closing marker.
    fn skip_indent(&mut self, mut i: usize, end: usize, indent: usize) -> usize {
        let line_start = i;
        let expected = if self.indent_uses_tabs { b'\t' } else { b' ' };
        while i < end && i - line_start < indent && matches!(self.source_bytes[i], b' ' | b'\t') {
            if self.source_bytes[i] != expected {
                self.report_error(
                    SourceSpan::new(i, i + 1),
                    "invalid indentation: tabs and spaces cannot be mixed",
                );
            }
            i += 1;
        }
        if i - line_start < indent
            && i < end
            && self.source_bytes[i] != b'\n'
            && self.source_bytes[i] != b'\r'
        {
            self.report_error(
                SourceSpan::new(line_start, i),
                "invalid body indentation level: expecting an indentation level of at least the closing marker's",
            );
        }
        i
    }

    /// Splits `src[start..end]` into literal text and embedded expressions.
    fn interpolate_part_items(
        &mut self,
        start: usize,
        end: usize,
        mode: QuoteKind,
        indent: usize,
    ) -> Vec<StringPart> {
        let src = self.source_bytes;
        let mut parts = Vec::new();
        let mut literal = Vec::new();
        let mut i = start;
        let mut at_line_start = mode == QuoteKind::Heredoc;
        while i < end {
            if at_line_start {
                at_line_start = false;
                if indent > 0 {
                    i = self.skip_indent(i, end, indent);
                    continue;
                }
            }
            let b = src[i];
            match (b, src.get(i + 1).copied().filter(|_| i + 1 < end)) {
                (b'\\', Some(_)) => {
                    i = self.decode_escape(i, end, mode, &mut literal);
                }
                (b'$', Some(c)) if is_ident_start(c) => {
                    flush_literal(&mut parts, &mut literal);
                    let (expr, next) = self.parse_simple_interpolation(i, end);
                    parts.push(StringPart::Expr(expr));
                    i = next;
                }
                (b'$', Some(b'{')) => {
                    flush_literal(&mut parts, &mut literal);
                    let (expr, next) = self.parse_dollar_brace(i, end);
                    parts.push(StringPart::Expr(expr));
                    i = next;
                }
                (b'{', Some(b'$')) => {
                    flush_literal(&mut parts, &mut literal);
                    let (tokens, close) = self.collect_braced_token_items(i, end);
                    let expr = self.parse_sub_expr(tokens, SourceSpan::new(i, close));
                    parts.push(StringPart::Expr(expr));
                    i = close;
                }
                _ => {
                    literal.push(b);
                    at_line_start = b == b'\n';
                    i += 1;
                }
            }
        }
        flush_literal(&mut parts, &mut literal);
        parts
    }

    /// Decodes the escape sequence at `src[i]` (a backslash) into `out` and
    /// returns the position after it.
    fn decode_escape(&mut self, i: usize, end: usize, mode: QuoteKind, out: &mut Vec<u8>) -> usize {
        let src = self.source_bytes;
        let c = src[i + 1];
        let simple = match c {
            b'n' => Some(b'\n'),
            b't' => Some(b'\t'),
            b'r' => Some(b'\r'),
            b'v' => Some(0x0b),
            b'e' => Some(0x1b),
            b'f' => Some(0x0c),
            b'\\' => Some(b'\\'),
            b'$' => Some(b'$'),
            b'"' if mode == QuoteKind::Double => Some(b'"'),
            b'`' if mode == QuoteKind::Backtick => Some(b'`'),
            _ => None,
        };
        if let Some(byte) = simple {
            out.push(byte);
            return i + 2;
        }
        let digits = |from: usize, max: usize, pred: fn(&u8) -> bool| {
            src[from..end.min(from + max)]
                .iter()
                .take_while(|b| pred(b))
                .count()
        };
        match c {
            b'0'..=b'7' => {
                let n = digits(i + 1, 3, |b| matches!(b, b'0'..=b'7'));
                let text = std::str::from_utf8(&src[i + 1..i + 1 + n]).unwrap();
                // Values over \\377 wrap around; PHP only warns about it.
                let value = u32::from_str_radix(text, 8).unwrap();
                out.push(value as u8);
                i + 1 + n
            }
            b'x' if digits(i + 2, 2, u8::is_ascii_hexdigit) > 0 => {
                let n = digits(i + 2, 2, u8::is_ascii_hexdigit);
                let text = std::str::from_utf8(&src[i + 2..i + 2 + n]).unwrap();
                out.push(u8::from_str_radix(text, 16).unwrap());
                i + 2 + n
            }
            b'u' if src.get(i + 2) == Some(&b'{') => {
                let close = src[i + 3..end]
                    .iter()
                    .position(|&b| b == b'}')
                    .map(|p| i + 3 + p);
                let Some(close) = close else {
                    self.report_error(
                        SourceSpan::new(i, end),
                        "invalid UTF-8 codepoint escape sequence: missing '}'",
                    );
                    return end;
                };
                let hex = std::str::from_utf8(&src[i + 3..close]).unwrap_or("");
                match u32::from_str_radix(hex, 16).ok().and_then(char::from_u32) {
                    Some(ch) => {
                        let mut buf = [0u8; 4];
                        out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                    }
                    None => self.report_error(
                        SourceSpan::new(i, close + 1),
                        "invalid UTF-8 codepoint escape sequence",
                    ),
                }
                close + 1
            }
            _ => {
                // Not an escape: the backslash stays.
                out.push(b'\\');
                out.push(c);
                i + 2
            }
        }
    }

    /// `$name`, optionally followed by one `[key]` or `->prop` / `?->prop`.
    fn parse_simple_interpolation(&mut self, start: usize, end: usize) -> (ExprNode, usize) {
        let src = self.source_bytes;
        let mut i = start + 1;
        while i < end && is_ident_continue(src[i]) {
            i += 1;
        }
        let var = ExprNode {
            expr_kind: ExprKind::Variable(ByteString::from(&src[start + 1..i])),
            source_span: SourceSpan::new(start, i),
        };

        // `$a[key]`
        if i < end && src[i] == b'[' {
            if let Some((index, next)) = self.parse_simple_offset(i + 1, end) {
                let span = SourceSpan::new(start, next);
                let kind = ExprKind::ArrayDim {
                    array_expr: Box::new(var),
                    index_expr: Some(Box::new(index)),
                };
                return (
                    ExprNode {
                        expr_kind: kind,
                        source_span: span,
                    },
                    next,
                );
            }
            return (var, i);
        }

        // `$a->b` or `$a?->b`
        let arrow = if src[i..end].starts_with(b"->") {
            Some((2, false))
        } else if src[i..end].starts_with(b"?->") {
            Some((3, true))
        } else {
            None
        };
        if let Some((len, nullsafe)) = arrow {
            let name_start = i + len;
            if name_start < end && is_ident_start(src[name_start]) {
                let mut j = name_start;
                while j < end && is_ident_continue(src[j]) {
                    j += 1;
                }
                let property = MemberName::Ident(IdentNode {
                    name_text: ByteString::from(&src[name_start..j]),
                    source_span: SourceSpan::new(name_start, j),
                });
                let kind = ExprKind::PropertyFetch {
                    object_expr: Box::new(var),
                    property_name: property,
                    is_nullsafe: nullsafe,
                };
                return (
                    ExprNode {
                        expr_kind: kind,
                        source_span: SourceSpan::new(start, j),
                    },
                    j,
                );
            }
        }
        (var, i)
    }

    /// The key inside `"$a[...]"`: a bare word (string key), a number, or a
    /// variable. Returns the key and the position after `]`.
    fn parse_simple_offset(&mut self, start: usize, end: usize) -> Option<(ExprNode, usize)> {
        let src = self.source_bytes;
        let close = start + src[start..end].iter().position(|&b| b == b']')?;
        let text = &src[start..close];
        let span = SourceSpan::new(start, close);
        let number = text.strip_prefix(b"-").unwrap_or(text);
        let kind = if let Some(name) = text.strip_prefix(b"$") {
            if name.is_empty()
                || !is_ident_start(name[0])
                || !name.iter().all(|&b| is_ident_continue(b))
            {
                return None;
            }
            ExprKind::Variable(ByteString::from(name))
        } else if is_number_literal(number) {
            // Like PHP: a canonical decimal integer that fits is an int key
            // ("$a[12]", "$a[-1]"); anything else ("$a[012]", "$a[0x1]",
            // "$a[-0]", "$a[1_0]", or overflow) is a string key.
            let s = std::str::from_utf8(text).unwrap();
            let canonical =
                number == b"0" || (number[0] != b'0' && number.iter().all(u8::is_ascii_digit));
            match s.parse::<i64>() {
                Ok(v) if canonical && s != "-0" => ExprKind::Int(v),
                _ => ExprKind::String(ByteString::from(text)),
            }
        } else if !text.is_empty()
            && is_ident_start(text[0])
            && text.iter().all(|&b| is_ident_continue(b))
        {
            ExprKind::String(ByteString::from(text))
        } else {
            self.report_error(
                span,
                "syntax error in string offset: expected a name, number or variable",
            );
            ExprKind::Error
        };
        Some((
            ExprNode {
                expr_kind: kind,
                source_span: span,
            },
            close + 1,
        ))
    }

    /// `${name}`, `${name[expr]}` or `${expr}`.
    fn parse_dollar_brace(&mut self, start: usize, end: usize) -> (ExprNode, usize) {
        let (tokens, close) = self.collect_braced_token_items(start + 1, end);
        let span = SourceSpan::new(start, close);
        // Like PHP's lexer, any word followed by `}` or `[` is a variable
        // name here, even a keyword: `"${var}"`, `"${list[0]}"`.
        let simple_name = tokens
            .first()
            .filter(|t| {
                (t.token_kind == T::Identifier || t.token_kind.is_keyword())
                    && self
                        .get_token_text(**t)
                        .iter()
                        .all(|&b| is_ident_continue(b))
            })
            .copied();
        let expr = match (simple_name, tokens.get(1).map(|t| t.token_kind)) {
            // `${name}` is the variable $name.
            (Some(name), Some(T::Eof)) => ExprNode {
                expr_kind: ExprKind::Variable(ByteString::from(self.get_token_text(name))),
                source_span: span,
            },
            // `${name[expr]}` is $name[expr].
            (Some(name), Some(T::LBracket)) => {
                let var = ExprNode {
                    expr_kind: ExprKind::Variable(ByteString::from(self.get_token_text(name))),
                    source_span: name.source_span,
                };
                let rest = tokens[2..].to_vec();
                let mut index_tokens = rest;
                // Drop the final `]` before Eof.
                let eof = index_tokens.pop().unwrap();
                if index_tokens.last().map(|t| t.token_kind) == Some(T::RBracket) {
                    index_tokens.pop();
                } else {
                    self.report_error(span, "syntax error: expected ']' in string interpolation");
                }
                index_tokens.push(eof);
                let index = self.parse_sub_expr(index_tokens, span);
                ExprNode {
                    expr_kind: ExprKind::ArrayDim {
                        array_expr: Box::new(var),
                        index_expr: Some(Box::new(index)),
                    },
                    source_span: span,
                }
            }
            _ => {
                let inner = self.parse_sub_expr(tokens, span);
                ExprNode {
                    expr_kind: ExprKind::VariableVariable(Box::new(inner)),
                    source_span: span,
                }
            }
        };
        (expr, close)
    }

    /// Lexes PHP code starting after the `{` at `brace` up to its matching
    /// `}`. Returns the inner tokens (ending in `Eof`) and the position
    /// after the `}`.
    fn collect_braced_token_items(&mut self, brace: usize, end: usize) -> (Vec<PhpToken>, usize) {
        let mut lexer = PhpLexer::create_in_php_at(self.source_bytes, self.php_version, brace + 1);
        let mut tokens = Vec::new();
        let mut depth = 1;
        loop {
            let token = lexer.lex_next_token();
            if token.source_span.start_offset as usize >= end || token.token_kind == T::Eof {
                self.report_error(
                    SourceSpan::new(brace, end),
                    "syntax error: unclosed '{' in string",
                );
                tokens.push(PhpToken::new(T::Eof, SourceSpan::new(end, end)));
                return (tokens, end);
            }
            match token.token_kind {
                T::Whitespace | T::LineComment | T::BlockComment | T::DocComment => continue,
                T::LBrace => depth += 1,
                T::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        tokens.push(PhpToken::new(
                            T::Eof,
                            SourceSpan::new(
                                token.source_span.start_offset as usize,
                                token.source_span.start_offset as usize,
                            ),
                        ));
                        return (tokens, token.source_span.end_offset as usize);
                    }
                }
                _ => {}
            }
            tokens.push(token);
        }
    }

    /// Parses one expression from `tokens` (ending in `Eof`).
    fn parse_sub_expr(&mut self, tokens: Vec<PhpToken>, span: SourceSpan) -> ExprNode {
        let docs = vec![None; tokens.len()];
        let mut sub =
            PhpParser::create_from_token_items(self.source_bytes, self.php_version, tokens, docs);
        sub.nesting_depth = self.nesting_depth;
        let expr = if sub.is_at_kind(T::Eof) {
            sub.report_error(
                span,
                "syntax error: empty expression in string interpolation",
            );
            ExprNode {
                expr_kind: ExprKind::Error,
                source_span: span,
            }
        } else {
            sub.parse_expr()
        };
        if !sub.is_at_kind(T::Eof) {
            sub.report_expected("'}' to end the interpolated expression");
        }
        self.error_items.append(&mut sub.error_items);
        expr
    }
}

fn flush_literal(parts: &mut Vec<StringPart>, literal: &mut Vec<u8>) {
    if !literal.is_empty() {
        parts.push(StringPart::Literal(ByteString(std::mem::take(literal))));
    }
}

/// A string with no interpolation becomes a plain `String`.
fn convert_part_items_to_expr(mut parts: Vec<StringPart>) -> ExprKind {
    match parts.len() {
        0 => ExprKind::String(ByteString::default()),
        1 if matches!(parts[0], StringPart::Literal(_)) => match parts.pop() {
            Some(StringPart::Literal(bytes)) => ExprKind::String(bytes),
            _ => unreachable!(),
        },
        _ => ExprKind::Interpolated(parts),
    }
}

/// Single-quoted strings only understand `\'` and `\\`.
fn unescape_single_quoted(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'\\' && matches!(raw.get(i + 1), Some(b'\\' | b'\'')) {
            out.push(raw[i + 1]);
            i += 2;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    out
}

/// A PHP integer literal: decimal, `0x`, `0b`, `0o` or legacy octal, with
/// `_` only between digits.
fn is_number_literal(text: &[u8]) -> bool {
    let lower = text.to_ascii_lowercase();
    let (digits, is_digit): (&[u8], fn(&u8) -> bool) = match lower.as_slice() {
        [b'0', b'x', rest @ ..] => (rest, u8::is_ascii_hexdigit),
        [b'0', b'b', rest @ ..] => (rest, |b| matches!(b, b'0' | b'1')),
        [b'0', b'o', rest @ ..] => (rest, |b| matches!(b, b'0'..=b'7')),
        _ => (&lower, u8::is_ascii_digit),
    };
    !digits.is_empty()
        && digits
            .split(|&b| b == b'_')
            .all(|part| !part.is_empty() && part.iter().all(is_digit))
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b >= 0x80
}

fn is_ident_continue(b: u8) -> bool {
    is_ident_start(b) || b.is_ascii_digit()
}
