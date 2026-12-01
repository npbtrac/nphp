//! A lossless PHP lexer.
//!
//! Every byte of the input belongs to exactly one token, including whitespace
//! and comments, so joining all token texts reproduces the source exactly.
//! That makes the lexer usable for formatters and IDE tooling as well as the
//! compiler.

use crate::php_token::{PhpToken, SourceSpan, TokenKind, find_keyword_kind};
use crate::php_version::PhpVersion;

/// A problem found while lexing. Lexing always continues after an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub source_span: SourceSpan,
    pub error_message: String,
}

pub struct LexResult {
    /// All tokens, ending with exactly one [`TokenKind::Eof`].
    pub token_items: Vec<PhpToken>,
    pub error_items: Vec<LexError>,
}

/// Lex a whole file as the latest supported PHP version.
pub fn lex_source(source_bytes: &[u8]) -> LexResult {
    lex_source_with_version(source_bytes, PhpVersion::LATEST_VERSION)
}

/// Lex a whole file as a specific PHP version.
pub fn lex_source_with_version(source_bytes: &[u8], php_version: PhpVersion) -> LexResult {
    let mut source_lexer = PhpLexer::create_with_version(source_bytes, php_version);
    let mut token_items = Vec::with_capacity(source_bytes.len() / 4);
    loop {
        let next_token = source_lexer.lex_next_token();
        token_items.push(next_token);
        if next_token.token_kind == TokenKind::Eof {
            break;
        }
    }
    LexResult {
        token_items,
        error_items: source_lexer.error_items,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LexMode {
    /// Outside `<?php ... ?>`.
    Html,
    /// Inside PHP code.
    Php,
}

pub struct PhpLexer<'a> {
    source_bytes: &'a [u8],
    php_version: PhpVersion,
    byte_pos: usize,
    lex_mode: LexMode,
    /// The last non-trivia token was `->` or `?->`, so the next word is a
    /// property or method name, never a keyword (`$obj->class`).
    after_arrow: bool,
    /// Progress through `__halt_compiler ( ) ;`. Once complete, the rest of
    /// the file is raw data (used by `.phar` archives such as Composer).
    halt_state: HaltState,
    /// How many `{$...}` string interpolations enclose this lexer.
    nesting_depth: u32,
    error_items: Vec<LexError>,
}

/// Strings nested inside `{$...}` inside strings, deeper than this, are not
/// lexed further (prevents a stack overflow on hostile input).
const MAX_STRING_NESTING: u32 = 200;

#[derive(Clone, Copy, PartialEq, Eq)]
enum HaltState {
    None,
    /// Saw `__halt_compiler`, plus this many of `(`, `)`, `;`.
    Pending(u8),
    Done,
}

impl<'a> PhpLexer<'a> {
    pub fn new(source_bytes: &'a [u8]) -> Self {
        Self::create_with_version(source_bytes, PhpVersion::LATEST_VERSION)
    }

    pub fn create_with_version(source_bytes: &'a [u8], php_version: PhpVersion) -> Self {
        Self {
            source_bytes,
            php_version,
            byte_pos: 0,
            lex_mode: LexMode::Html,
            after_arrow: false,
            halt_state: HaltState::None,
            nesting_depth: 0,
            error_items: Vec::new(),
        }
    }

    /// A lexer that starts inside PHP code at byte `start_pos` instead of in HTML
    /// mode at the start. Used for code embedded in strings (`"{$a['b']}"`).
    pub fn create_in_php_at(
        source_bytes: &'a [u8],
        php_version: PhpVersion,
        start_pos: usize,
    ) -> Self {
        let mut nested_lexer = Self::create_with_version(source_bytes, php_version);
        nested_lexer.byte_pos = start_pos;
        nested_lexer.lex_mode = LexMode::Php;
        nested_lexer
    }

    pub fn get_error_items(&self) -> &[LexError] {
        &self.error_items
    }

    pub fn lex_next_token(&mut self) -> PhpToken {
        let start_pos = self.byte_pos;
        if start_pos >= self.source_bytes.len() {
            return PhpToken::new(TokenKind::Eof, SourceSpan::new(start_pos, start_pos));
        }
        if self.halt_state == HaltState::Done {
            // Everything after `__halt_compiler();` is raw data. PHP's
            // `token_get_all()` reports it as inline HTML too.
            self.byte_pos = self.source_bytes.len();
            return PhpToken::new(
                TokenKind::InlineHtml,
                SourceSpan::new(start_pos, self.byte_pos),
            );
        }
        let token_kind = match self.lex_mode {
            LexMode::Html => self.lex_html(),
            LexMode::Php => self.lex_php(),
        };
        debug_assert!(
            self.byte_pos > start_pos,
            "lexer made no progress at byte {start_pos}"
        );
        if !token_kind.is_trivia() {
            self.after_arrow = matches!(token_kind, TokenKind::Arrow | TokenKind::NullsafeArrow);
            self.halt_state = match (self.halt_state, token_kind) {
                (_, TokenKind::HaltCompiler) => HaltState::Pending(0),
                // `?>` may stand in for the final `;`.
                (HaltState::Pending(2), TokenKind::Semicolon | TokenKind::CloseTag) => {
                    HaltState::Done
                }
                (HaltState::Pending(step_count), _) if step_count < 2 => {
                    HaltState::Pending(step_count + 1)
                }
                (current_state, _) => current_state,
            };
        }
        PhpToken::new(token_kind, SourceSpan::new(start_pos, self.byte_pos))
    }

    // ------------------------------------------------------------------
    // Helpers
    // ------------------------------------------------------------------

    fn peek_byte(&self, peek_offset: usize) -> Option<u8> {
        self.source_bytes.get(self.byte_pos + peek_offset).copied()
    }

    fn get_remaining_bytes(&self) -> &'a [u8] {
        &self.source_bytes[self.byte_pos..]
    }

    fn eat_while(&mut self, byte_predicate: impl Fn(u8) -> bool) {
        while self.byte_pos < self.source_bytes.len()
            && byte_predicate(self.source_bytes[self.byte_pos])
        {
            self.byte_pos += 1;
        }
    }

    fn report_error(&mut self, start_pos: usize, error_message: impl Into<String>) {
        self.error_items.push(LexError {
            source_span: SourceSpan::new(start_pos, self.byte_pos),
            error_message: error_message.into(),
        });
    }

    // ------------------------------------------------------------------
    // HTML mode
    // ------------------------------------------------------------------

    fn lex_html(&mut self) -> TokenKind {
        if let Some((tag_kind, tag_length)) = find_open_tag_at(self.get_remaining_bytes()) {
            self.byte_pos += tag_length;
            self.lex_mode = LexMode::Php;
            return tag_kind;
        }
        while self.byte_pos < self.source_bytes.len() {
            if self.source_bytes[self.byte_pos] == b'<'
                && find_open_tag_at(self.get_remaining_bytes()).is_some()
            {
                break;
            }
            self.byte_pos += 1;
        }
        TokenKind::InlineHtml
    }

    // ------------------------------------------------------------------
    // PHP mode
    // ------------------------------------------------------------------

    fn lex_php(&mut self) -> TokenKind {
        use TokenKind::*;
        let current_byte = self.source_bytes[self.byte_pos];
        match current_byte {
            b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c => {
                self.eat_while(|next_byte| {
                    matches!(next_byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
                });
                Whitespace
            }
            b'#' if self.peek_byte(1) == Some(b'[') => {
                self.byte_pos += 2;
                AttributeStart
            }
            b'#' => self.lex_line_comment(),
            b'/' if self.peek_byte(1) == Some(b'/') => self.lex_line_comment(),
            b'/' if self.peek_byte(1) == Some(b'*') => self.lex_block_comment(),
            b'?' if self.peek_byte(1) == Some(b'>') => {
                self.byte_pos += 2;
                // `?>` swallows one directly following newline.
                match (self.peek_byte(0), self.peek_byte(1)) {
                    (Some(b'\r'), Some(b'\n')) => self.byte_pos += 2,
                    (Some(b'\n' | b'\r'), _) => self.byte_pos += 1,
                    _ => {}
                }
                self.lex_mode = LexMode::Html;
                CloseTag
            }
            b'$' if self.peek_byte(1).is_some_and(is_ident_start) => {
                self.byte_pos += 1;
                self.eat_while(is_ident_continue);
                Variable
            }
            // Legacy binary-string prefix: b'...', b"...", b<<<EOT
            b'b' | b'B' if matches!(self.peek_byte(1), Some(b'\'' | b'"')) => {
                self.byte_pos += 1;
                let quote_byte = self.source_bytes[self.byte_pos];
                let string_kind = if quote_byte == b'"' {
                    DoubleQuotedString
                } else {
                    SingleQuotedString
                };
                self.lex_quoted_string(quote_byte, string_kind)
            }
            b'b' | b'B' if self.get_remaining_bytes()[1..].starts_with(b"<<<") => {
                self.byte_pos += 1;
                match self.lex_heredoc() {
                    Some(heredoc_kind) => heredoc_kind,
                    None => {
                        self.byte_pos -= 1;
                        self.lex_word()
                    }
                }
            }
            b'\'' => self.lex_quoted_string(b'\'', SingleQuotedString),
            b'"' => self.lex_quoted_string(b'"', DoubleQuotedString),
            b'`' => self.lex_quoted_string(b'`', BacktickString),
            b'<' if self.get_remaining_bytes().starts_with(b"<<<") => match self.lex_heredoc() {
                Some(heredoc_kind) => heredoc_kind,
                None => self.lex_operator(),
            },
            b'0'..=b'9' => self.lex_number(),
            b'.' if self
                .peek_byte(1)
                .is_some_and(|next_byte| next_byte.is_ascii_digit()) =>
            {
                self.lex_number()
            }
            b'(' => match self.lex_cast() {
                Some(cast_kind) => cast_kind,
                None => {
                    self.byte_pos += 1;
                    LParen
                }
            },
            b'\\' if self.peek_byte(1).is_some_and(is_ident_start) => {
                self.byte_pos += 1;
                self.lex_name_segment_items();
                FullyQualifiedName
            }
            start_byte if is_ident_start(start_byte) => self.lex_word(),
            _ => self.lex_operator(),
        }
    }

    /// `//` or `#` comment, up to (not including) the newline or a `?>`.
    fn lex_line_comment(&mut self) -> TokenKind {
        while let Some(current_byte) = self.peek_byte(0) {
            if current_byte == b'\n'
                || current_byte == b'\r'
                || (current_byte == b'?' && self.peek_byte(1) == Some(b'>'))
            {
                break;
            }
            self.byte_pos += 1;
        }
        TokenKind::LineComment
    }

    fn lex_block_comment(&mut self) -> TokenKind {
        let start_pos = self.byte_pos;
        // `/**` followed by whitespace is a doc comment; `/**/` is not.
        let is_doc_comment = self.peek_byte(2) == Some(b'*')
            && self
                .peek_byte(3)
                .is_some_and(|next_byte| next_byte.is_ascii_whitespace());
        self.byte_pos += 2;
        match find_bytes(self.get_remaining_bytes(), b"*/") {
            Some(end_index) => self.byte_pos += end_index + 2,
            None => {
                self.byte_pos = self.source_bytes.len();
                self.report_error(start_pos, "unterminated comment");
            }
        }
        if is_doc_comment {
            TokenKind::DocComment
        } else {
            TokenKind::BlockComment
        }
    }

    /// A quoted string ending at an unescaped `quote_byte`.
    fn lex_quoted_string(&mut self, quote_byte: u8, string_kind: TokenKind) -> TokenKind {
        let start_pos = self.byte_pos;
        self.byte_pos += 1;
        while let Some(current_byte) = self.peek_byte(0) {
            if current_byte == b'\\' {
                self.byte_pos = (self.byte_pos + 2).min(self.source_bytes.len());
            } else if quote_byte != b'\''
                && matches!(
                    (current_byte, self.peek_byte(1)),
                    (b'{', Some(b'$')) | (b'$', Some(b'{'))
                )
            {
                // `{$expr}` or `${expr}`: the code inside may contain quotes,
                // as in "{$a["key"]}", so skip it as PHP code.
                let brace_pos = if current_byte == b'{' {
                    self.byte_pos
                } else {
                    self.byte_pos + 1
                };
                self.byte_pos = self.find_braced_code_end(brace_pos);
            } else {
                self.byte_pos += 1;
                if current_byte == quote_byte {
                    return string_kind;
                }
            }
        }
        self.report_error(start_pos, "unterminated string");
        string_kind
    }

    /// Given the position of a `{` that opens PHP code inside a string,
    /// returns the position just after its matching `}`.
    fn find_braced_code_end(&mut self, brace_pos: usize) -> usize {
        if self.nesting_depth >= MAX_STRING_NESTING {
            self.byte_pos = self.source_bytes.len();
            self.report_error(brace_pos, "strings are nested too deeply inside {$...}");
            return self.source_bytes.len();
        }
        let mut inner_lexer =
            PhpLexer::create_in_php_at(self.source_bytes, self.php_version, brace_pos + 1);
        inner_lexer.nesting_depth = self.nesting_depth + 1;
        let mut brace_depth = 1;
        loop {
            // Strings inside `{$...}` recurse back here.
            let inner_token = crate::php_parser::grow_stack(|| inner_lexer.lex_next_token());
            match inner_token.token_kind {
                TokenKind::LBrace => brace_depth += 1,
                TokenKind::RBrace => {
                    brace_depth -= 1;
                    if brace_depth == 0 {
                        return inner_token.source_span.end_offset as usize;
                    }
                }
                TokenKind::Eof => {
                    self.error_items.append(&mut inner_lexer.error_items);
                    return self.source_bytes.len();
                }
                _ => {}
            }
        }
    }

    /// `<<<LABEL`, `<<<"LABEL"` or `<<<'LABEL'`, through the closing label.
    /// Returns `None` (consuming nothing) if this is not a heredoc start.
    fn lex_heredoc(&mut self) -> Option<TokenKind> {
        let source_text = self.source_bytes;
        let start_pos = self.byte_pos;
        let mut byte_index = start_pos + 3;
        while matches!(source_text.get(byte_index), Some(b' ' | b'\t')) {
            byte_index += 1;
        }
        let quote_byte = match source_text.get(byte_index) {
            Some(&quote_char @ (b'\'' | b'"')) => {
                byte_index += 1;
                Some(quote_char)
            }
            _ => None,
        };
        if !source_text
            .get(byte_index)
            .copied()
            .is_some_and(is_ident_start)
        {
            return None;
        }
        let label_start = byte_index;
        while source_text
            .get(byte_index)
            .copied()
            .is_some_and(is_ident_continue)
        {
            byte_index += 1;
        }
        let label_text = &source_text[label_start..byte_index];
        if let Some(expected_quote) = quote_byte {
            if source_text.get(byte_index) != Some(&expected_quote) {
                return None;
            }
            byte_index += 1;
        }
        match source_text.get(byte_index) {
            Some(b'\n') => byte_index += 1,
            Some(b'\r') => {
                byte_index += 1;
                if source_text.get(byte_index) == Some(&b'\n') {
                    byte_index += 1;
                }
            }
            _ => return None,
        }
        let is_nowdoc = quote_byte == Some(b'\'');
        let doc_kind = if is_nowdoc {
            TokenKind::Nowdoc
        } else {
            TokenKind::Heredoc
        };

        // The closing label sits at the start of a line, optionally indented
        // (PHP 7.3+), and must not be followed by an identifier character.
        // In a heredoc, code inside `{$...}` / `${...}` is skipped: it may
        // contain another heredoc with the same label.
        let mut line_start = byte_index;
        loop {
            let mut label_pos = line_start;
            while matches!(source_text.get(label_pos), Some(b' ' | b'\t')) {
                label_pos += 1;
            }
            if source_text[label_pos..].starts_with(label_text)
                && !source_text
                    .get(label_pos + label_text.len())
                    .copied()
                    .is_some_and(is_ident_continue)
            {
                self.byte_pos = label_pos + label_text.len();
                return Some(doc_kind);
            }
            // Find the start of the next line.
            let mut scan_pos = line_start;
            loop {
                match source_text.get(scan_pos) {
                    None => {
                        self.byte_pos = source_text.len();
                        self.report_error(start_pos, "unterminated heredoc: missing closing label");
                        return Some(doc_kind);
                    }
                    Some(b'\n') => {
                        line_start = scan_pos + 1;
                        break;
                    }
                    Some(b'\\')
                        if !is_nowdoc
                            && source_text
                                .get(scan_pos + 1)
                                .is_some_and(|&next_byte| next_byte != b'\n') =>
                    {
                        scan_pos += 2
                    }
                    Some(b'{') if !is_nowdoc && source_text.get(scan_pos + 1) == Some(&b'$') => {
                        scan_pos = self.find_braced_code_end(scan_pos);
                    }
                    Some(b'$') if !is_nowdoc && source_text.get(scan_pos + 1) == Some(&b'{') => {
                        scan_pos = self.find_braced_code_end(scan_pos + 1);
                    }
                    Some(_) => scan_pos += 1,
                }
            }
        }
    }

    fn lex_number(&mut self) -> TokenKind {
        if self.peek_byte(0) == Some(b'0') {
            let radix_predicate: Option<fn(u8) -> bool> = match self.peek_byte(1) {
                Some(b'x' | b'X') => Some(|digit_byte| digit_byte.is_ascii_hexdigit()),
                Some(b'b' | b'B') => Some(|digit_byte| matches!(digit_byte, b'0' | b'1')),
                Some(b'o' | b'O') => Some(|digit_byte| matches!(digit_byte, b'0'..=b'7')),
                _ => None,
            };
            if let Some(is_radix_digit) = radix_predicate
                && self.peek_byte(2).is_some_and(is_radix_digit)
            {
                self.byte_pos += 2;
                self.skip_digit_run(is_radix_digit);
                return TokenKind::IntLiteral;
            }
        }

        let is_decimal_digit = |digit_byte: u8| digit_byte.is_ascii_digit();
        let mut is_float = false;
        self.skip_digit_run(is_decimal_digit);
        if self.peek_byte(0) == Some(b'.') {
            is_float = true;
            self.byte_pos += 1;
            self.skip_digit_run(is_decimal_digit);
        }
        if matches!(self.peek_byte(0), Some(b'e' | b'E')) {
            let sign_length = usize::from(matches!(self.peek_byte(1), Some(b'+' | b'-')));
            if self
                .peek_byte(1 + sign_length)
                .is_some_and(is_decimal_digit)
            {
                is_float = true;
                self.byte_pos += 1 + sign_length;
                self.skip_digit_run(is_decimal_digit);
            }
        }
        if is_float {
            TokenKind::FloatLiteral
        } else {
            TokenKind::IntLiteral
        }
    }

    /// Digits with `_` separators, which PHP only allows between two
    /// digits: `1_000` is one number, but `1_000_` and `1__0` are not.
    fn skip_digit_run(&mut self, is_digit: fn(u8) -> bool) {
        let start_pos = self.byte_pos;
        while let Some(current_byte) = self.peek_byte(0) {
            let after_digit = self.byte_pos > start_pos;
            if is_digit(current_byte)
                || (current_byte == b'_' && after_digit && self.peek_byte(1).is_some_and(is_digit))
            {
                self.byte_pos += 1;
            } else {
                break;
            }
        }
    }

    /// `(int)`, `( string )`, ... Returns `None` (consuming nothing) if the
    /// parenthesis is not a cast.
    fn lex_cast(&mut self) -> Option<TokenKind> {
        use TokenKind::*;
        let source_text = self.source_bytes;
        let mut byte_index = self.byte_pos + 1;
        while matches!(source_text.get(byte_index), Some(b' ' | b'\t')) {
            byte_index += 1;
        }
        let word_start = byte_index;
        while source_text
            .get(byte_index)
            .is_some_and(|next_byte| next_byte.is_ascii_alphabetic())
        {
            byte_index += 1;
        }
        let cast_word = source_text[word_start..byte_index].to_ascii_lowercase();
        while matches!(source_text.get(byte_index), Some(b' ' | b'\t')) {
            byte_index += 1;
        }
        if source_text.get(byte_index) != Some(&b')') {
            return None;
        }
        let cast_kind = match cast_word.as_slice() {
            b"int" | b"integer" => IntCast,
            b"float" | b"double" => FloatCast,
            b"string" | b"binary" => StringCast,
            b"bool" | b"boolean" => BoolCast,
            b"array" => ArrayCast,
            b"object" => ObjectCast,
            b"unset" => UnsetCast,
            b"void" => VoidCast,
            _ => return None,
        };
        self.byte_pos = byte_index + 1;
        Some(cast_kind)
    }

    /// Consumes `Foo` and any following `\Bar` segments. Returns whether any
    /// `\` segments were found.
    fn lex_name_segment_items(&mut self) -> bool {
        self.eat_while(is_ident_continue);
        let mut is_qualified = false;
        while self.peek_byte(0) == Some(b'\\') && self.peek_byte(1).is_some_and(is_ident_start) {
            self.byte_pos += 1;
            self.eat_while(is_ident_continue);
            is_qualified = true;
        }
        is_qualified
    }

    /// An identifier, keyword, or qualified name.
    fn lex_word(&mut self) -> TokenKind {
        let start_pos = self.byte_pos;
        if self.lex_name_segment_items() {
            let path_text = &self.source_bytes[start_pos..self.byte_pos];
            let first_segment = path_text
                .split(|&next_byte| next_byte == b'\\')
                .next()
                .unwrap_or_default();
            return if first_segment.eq_ignore_ascii_case(b"namespace") {
                TokenKind::RelativeName
            } else {
                TokenKind::QualifiedName
            };
        }
        if self.after_arrow {
            return TokenKind::Identifier;
        }
        let word_text = &self.source_bytes[start_pos..self.byte_pos];
        if word_text.eq_ignore_ascii_case(b"enum") {
            return self.lex_contextual_enum();
        }
        let Some(keyword_kind) = find_keyword_kind(word_text) else {
            return TokenKind::Identifier;
        };
        let rest_bytes = self.get_remaining_bytes();
        match keyword_kind {
            // `yield from` (with whitespace between) is one token.
            TokenKind::Yield => {
                let space_count = rest_bytes
                    .iter()
                    .take_while(|next_byte| next_byte.is_ascii_whitespace())
                    .count();
                let after_space = &rest_bytes[space_count..];
                if space_count > 0
                    && after_space.len() > 4
                    && after_space[..4].eq_ignore_ascii_case(b"from")
                    && !is_ident_continue(after_space[4])
                {
                    self.byte_pos += space_count + 4;
                    TokenKind::YieldFrom
                } else {
                    TokenKind::Yield
                }
            }
            // PHP 8.4 asymmetric visibility: `private(set)` is one token.
            TokenKind::Public | TokenKind::Protected | TokenKind::Private
                if rest_bytes.len() >= 5 && rest_bytes[..5].eq_ignore_ascii_case(b"(set)") =>
            {
                self.byte_pos += 5;
                match keyword_kind {
                    TokenKind::Public => TokenKind::PublicSet,
                    TokenKind::Protected => TokenKind::ProtectedSet,
                    _ => TokenKind::PrivateSet,
                }
            }
            _ => keyword_kind,
        }
    }

    /// `enum` is only a keyword when followed by whitespace or comments and
    /// then a name other than `extends`/`implements`, as in PHP's lexer.
    fn lex_contextual_enum(&self) -> TokenKind {
        let source_text = self.source_bytes;
        let mut byte_index = self.byte_pos;
        loop {
            let before_index = byte_index;
            while source_text
                .get(byte_index)
                .is_some_and(|next_byte| next_byte.is_ascii_whitespace())
            {
                byte_index += 1;
            }
            let rest_bytes = &source_text[byte_index..];
            if rest_bytes.starts_with(b"/*") {
                match find_bytes(&rest_bytes[2..], b"*/") {
                    Some(comment_length) => byte_index += comment_length + 4,
                    None => return TokenKind::Identifier,
                }
            } else if rest_bytes.starts_with(b"//")
                || (rest_bytes.starts_with(b"#") && !rest_bytes.starts_with(b"#["))
            {
                byte_index += rest_bytes
                    .iter()
                    .position(|&next_byte| next_byte == b'\n')
                    .unwrap_or(rest_bytes.len());
            }
            if byte_index == before_index {
                break;
            }
        }
        let after_bytes = &source_text[byte_index..];
        let has_prefix_ignoring_case = |prefix_word: &[u8]| {
            after_bytes.len() >= prefix_word.len()
                && after_bytes[..prefix_word.len()].eq_ignore_ascii_case(prefix_word)
        };
        if byte_index == self.byte_pos
            || has_prefix_ignoring_case(b"extends")
            || has_prefix_ignoring_case(b"implements")
            || !after_bytes.first().copied().is_some_and(is_ident_start)
        {
            TokenKind::Identifier
        } else {
            TokenKind::Enum
        }
    }

    fn lex_operator(&mut self) -> TokenKind {
        let rest_bytes = self.get_remaining_bytes();
        for &(operator_text, operator_kind) in OPERATOR_ITEMS {
            if rest_bytes.starts_with(operator_text) {
                self.byte_pos += operator_text.len();
                return operator_kind;
            }
        }
        // Unknown byte: report it and keep going.
        let start_pos = self.byte_pos;
        self.byte_pos += 1;
        self.report_error(
            start_pos,
            format!(
                "unexpected character 0x{:02x}",
                self.source_bytes[start_pos]
            ),
        );
        TokenKind::Error
    }
}

/// Operators, longest first so the first match is the longest match.
const OPERATOR_ITEMS: &[(&[u8], TokenKind)] = {
    use TokenKind::*;
    &[
        (b"<<=", ShlEq),
        (b">>=", ShrEq),
        (b"**=", StarStarEq),
        (b"...", Ellipsis),
        (b"<=>", Spaceship),
        (b"===", EqEqEq),
        (b"!==", BangEqEq),
        (b"??=", QuestionQuestionEq),
        (b"?->", NullsafeArrow),
        (b"++", PlusPlus),
        (b"--", MinusMinus),
        (b"->", Arrow),
        (b"=>", DoubleArrow),
        (b"::", DoubleColon),
        (b"==", EqEq),
        (b"!=", BangEq),
        (b"<>", LtGt),
        (b"<=", LtEq),
        (b">=", GtEq),
        (b"&&", AmpAmp),
        (b"||", PipePipe),
        (b"??", QuestionQuestion),
        (b"+=", PlusEq),
        (b"-=", MinusEq),
        (b"*=", StarEq),
        (b"/=", SlashEq),
        (b".=", DotEq),
        (b"%=", PercentEq),
        (b"&=", AmpEq),
        (b"|=", PipeEq),
        (b"^=", CaretEq),
        (b"<<", Shl),
        (b">>", Shr),
        (b"**", StarStar),
        (b"|>", PipeGreater),
        (b";", Semicolon),
        (b",", Comma),
        (b"(", LParen),
        (b")", RParen),
        (b"[", LBracket),
        (b"]", RBracket),
        (b"{", LBrace),
        (b"}", RBrace),
        (b"+", Plus),
        (b"-", Minus),
        (b"*", Star),
        (b"/", Slash),
        (b"%", Percent),
        (b"=", Eq),
        (b"<", Lt),
        (b">", Gt),
        (b"!", Bang),
        (b".", Dot),
        (b"?", Question),
        (b":", Colon),
        (b"&", Amp),
        (b"|", Pipe),
        (b"^", Caret),
        (b"~", Tilde),
        (b"@", At),
        (b"$", Dollar),
        (b"\\", Backslash),
    ]
};

/// Recognizes `<?php` (followed by whitespace or EOF) and `<?=`.
/// Returns the token kind and its length in bytes.
fn find_open_tag_at(rest_bytes: &[u8]) -> Option<(TokenKind, usize)> {
    if rest_bytes.starts_with(b"<?=") {
        return Some((TokenKind::OpenTagWithEcho, 3));
    }
    if rest_bytes.len() < 5 || !rest_bytes[..5].eq_ignore_ascii_case(b"<?php") {
        return None;
    }
    let tag_length = match (rest_bytes.get(5), rest_bytes.get(6)) {
        (None, _) => 5,
        (Some(b'\r'), Some(b'\n')) => 7,
        (Some(b' ' | b'\t' | b'\n' | b'\r'), _) => 6,
        _ => return None,
    };
    Some((TokenKind::OpenTag, tag_length))
}

fn is_ident_start(current_byte: u8) -> bool {
    current_byte.is_ascii_alphabetic() || current_byte == b'_' || current_byte >= 0x80
}

fn is_ident_continue(current_byte: u8) -> bool {
    is_ident_start(current_byte) || current_byte.is_ascii_digit()
}

fn find_bytes(haystack_bytes: &[u8], needle_bytes: &[u8]) -> Option<usize> {
    haystack_bytes
        .windows(needle_bytes.len())
        .position(|window_bytes| window_bytes == needle_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::*;

    /// Non-trivia token kinds, without the final `Eof`.
    fn collect_kind_items(source_text: &str) -> Vec<TokenKind> {
        lex_source(source_text.as_bytes())
            .token_items
            .iter()
            .map(|each_token| each_token.token_kind)
            .filter(|each_kind| !each_kind.is_trivia() && *each_kind != Eof)
            .collect()
    }

    fn collect_text_items(source_text: &str) -> Vec<String> {
        let lex_result = lex_source(source_text.as_bytes());
        lex_result
            .token_items
            .iter()
            .filter(|each_token| !each_token.token_kind.is_trivia() && each_token.token_kind != Eof)
            .map(|each_token| {
                String::from_utf8_lossy(each_token.get_source_text(source_text.as_bytes()))
                    .into_owned()
            })
            .collect()
    }

    fn assert_lossless(source_text: &str) {
        let lex_result = lex_source(source_text.as_bytes());
        let mut byte_pos = 0;
        let mut rebuilt_bytes = Vec::new();
        for each_token in &lex_result.token_items {
            assert_eq!(
                each_token.source_span.start_offset as usize, byte_pos,
                "gap or overlap before {each_token:?}"
            );
            byte_pos = each_token.source_span.end_offset as usize;
            rebuilt_bytes.extend_from_slice(each_token.get_source_text(source_text.as_bytes()));
        }
        assert_eq!(rebuilt_bytes, source_text.as_bytes());
        assert_eq!(lex_result.token_items.last().unwrap().token_kind, Eof);
    }

    #[test]
    fn test_inline_html_and_tag_kind() {
        assert_eq!(
            collect_kind_items("<h1><?php echo 1; ?></h1><?= $x ?>"),
            vec![
                InlineHtml,
                OpenTag,
                Echo,
                IntLiteral,
                Semicolon,
                CloseTag,
                InlineHtml,
                OpenTagWithEcho,
                Variable,
                CloseTag
            ]
        );
        // `<?phpx` is not an open tag.
        assert_eq!(collect_kind_items("<?phpx"), vec![InlineHtml]);
    }

    #[test]
    fn test_close_tag_newline_swallowing() {
        let lex_result = lex_source(b"<?php ?>\n\nhi");
        let close_token = lex_result
            .token_items
            .iter()
            .find(|each_token| each_token.token_kind == CloseTag)
            .unwrap();
        assert_eq!(close_token.get_source_text(b"<?php ?>\n\nhi"), b"?>\n");
    }

    #[test]
    fn test_keyword_case_insensitivity() {
        assert_eq!(
            collect_kind_items("<?php ECHO Function fOrEaCh"),
            vec![OpenTag, Echo, Function, Foreach]
        );
        assert_eq!(
            collect_kind_items("<?php die exit"),
            vec![OpenTag, Exit, Exit]
        );
    }

    #[test]
    fn test_keyword_after_arrow_as_identifier() {
        assert_eq!(
            collect_kind_items("<?php $a->class ?-> list /* c */ -> echo"),
            vec![
                OpenTag,
                Variable,
                Arrow,
                Identifier,
                NullsafeArrow,
                Identifier,
                Arrow,
                Identifier
            ]
        );
        // But `Foo::class` keeps the keyword; the parser accepts it there.
        assert_eq!(
            collect_kind_items("<?php Foo::class"),
            vec![OpenTag, Identifier, DoubleColon, Class]
        );
    }

    #[test]
    fn test_name_kind() {
        assert_eq!(
            collect_kind_items(r"<?php Foo\Bar \Foo\Bar namespace\Foo \strlen"),
            vec![
                OpenTag,
                QualifiedName,
                FullyQualifiedName,
                RelativeName,
                FullyQualifiedName
            ]
        );
    }

    #[test]
    fn test_number_literal() {
        assert_eq!(
            collect_text_items("<?php 42 0x1F 0b1010 0o17 017 1_000_000 1.5 .5 1. 1e10 2.5E-3 7e"),
            vec![
                "<?php ",
                "42",
                "0x1F",
                "0b1010",
                "0o17",
                "017",
                "1_000_000",
                "1.5",
                ".5",
                "1.",
                "1e10",
                "2.5E-3",
                "7",
                "e"
            ]
        );
        // `_` only between digits, as in PHP.
        assert_eq!(
            collect_text_items("<?php 1_000_ 1__0 0x_1 1.5_0"),
            vec!["<?php ", "1_000", "_", "1", "__0", "0", "x_1", "1.5_0"]
        );
        assert_eq!(
            collect_text_items("<?php 100._0 1e_2"),
            vec!["<?php ", "100.", "_0", "1", "e_2"]
        );
        assert_eq!(
            collect_kind_items("<?php 42 1.5 1e3 0xff"),
            vec![OpenTag, IntLiteral, FloatLiteral, FloatLiteral, IntLiteral]
        );
    }

    #[test]
    fn test_string_literal() {
        assert_eq!(
            collect_text_items(r#"<?php 'it\'s' "say \"hi\" $x" `ls`"#),
            vec!["<?php ", r"'it\'s'", r#""say \"hi\" $x""#, "`ls`"]
        );
        assert_eq!(
            collect_text_items(r#"<?php "a {$b["k"]} c ${d} {$e->f("}")}" 'x'"#),
            vec!["<?php ", r#""a {$b["k"]} c ${d} {$e->f("}")}""#, "'x'"]
        );
        let lex_result = lex_source(b"<?php 'oops");
        assert_eq!(lex_result.error_items.len(), 1);
        assert_eq!(
            lex_result.error_items[0].error_message,
            "unterminated string"
        );
    }

    #[test]
    fn test_heredoc_and_nowdoc() {
        let source_text = "<?php $a = <<<EOT\nHello $name\nEOT;\n$b = <<<'RAW'\n  raw $x\n  RAW;\n$c = <<<\"Q\"\nQ;";
        assert_eq!(
            collect_kind_items(source_text),
            vec![
                OpenTag, Variable, Eq, Heredoc, Semicolon, Variable, Eq, Nowdoc, Semicolon,
                Variable, Eq, Heredoc, Semicolon
            ]
        );
        // A label inside the body that continues as an identifier is not the end.
        assert_eq!(
            collect_kind_items("<?php <<<A\nAB\nA;"),
            vec![OpenTag, Heredoc, Semicolon]
        );
        assert_lossless(source_text);
    }

    #[test]
    fn test_cast_kind() {
        assert_eq!(
            collect_kind_items("<?php (int)$a ( string ) $b (Boolean)$c (foo)"),
            vec![
                OpenTag, IntCast, Variable, StringCast, Variable, BoolCast, Variable, LParen,
                Identifier, RParen
            ]
        );
        // PHP 8.5 `(void)`; `(real)` was removed in PHP 8.0.
        assert_eq!(
            collect_kind_items("<?php (void) f(); (real)"),
            vec![
                OpenTag, VoidCast, Identifier, LParen, RParen, Semicolon, LParen, Identifier,
                RParen
            ]
        );
    }

    #[test]
    fn test_comment_and_attribute() {
        let lex_result = lex_source(b"<?php // a ?> b");
        let kind_items: Vec<_> = lex_result
            .token_items
            .iter()
            .map(|each_token| each_token.token_kind)
            .collect();
        assert_eq!(
            kind_items,
            vec![OpenTag, LineComment, CloseTag, InlineHtml, Eof]
        );

        let collect_all_kind_items = |source_text: &str| {
            lex_source(source_text.as_bytes())
                .token_items
                .iter()
                .map(|each_token| each_token.token_kind)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            collect_all_kind_items("<?php /** doc */"),
            vec![OpenTag, DocComment, Eof]
        );
        assert_eq!(
            collect_all_kind_items("<?php /**/"),
            vec![OpenTag, BlockComment, Eof]
        );
        assert_eq!(
            collect_all_kind_items("<?php # hash"),
            vec![OpenTag, LineComment, Eof]
        );
        assert_eq!(
            collect_kind_items("<?php #[Attr]"),
            vec![OpenTag, AttributeStart, Identifier, RBracket]
        );
    }

    #[test]
    fn test_operator_longest_match() {
        assert_eq!(
            collect_kind_items("<?php $a ??= $b <=> $c ** 2 ... !== <<= ?? ->"),
            vec![
                OpenTag,
                Variable,
                QuestionQuestionEq,
                Variable,
                Spaceship,
                Variable,
                StarStar,
                IntLiteral,
                Ellipsis,
                BangEqEq,
                ShlEq,
                QuestionQuestion,
                Arrow
            ]
        );
        assert_eq!(
            collect_kind_items("<?php $$a"),
            vec![OpenTag, Dollar, Variable]
        );
    }

    #[test]
    fn test_php_8_4_and_8_5_syntax() {
        // Pipe operator (8.5).
        assert_eq!(
            collect_kind_items("<?php $x |> trim(...) || $y"),
            vec![
                OpenTag,
                Variable,
                PipeGreater,
                Identifier,
                LParen,
                Ellipsis,
                RParen,
                PipePipe,
                Variable
            ]
        );
        // Asymmetric visibility and __PROPERTY__ (8.4).
        assert_eq!(
            collect_kind_items(
                "<?php public private(set) PROTECTED(SET) public (set) __PROPERTY__"
            ),
            vec![
                OpenTag,
                Public,
                PrivateSet,
                ProtectedSet,
                Public,
                LParen,
                Identifier,
                RParen,
                MagicProperty
            ]
        );
        // `readonly` is always a keyword, even in `readonly()`; the parser
        // accepts it as a function name (checked against PHP 8.4 and 8.5).
        assert_eq!(
            collect_kind_items("<?php readonly class A {} readonly ()"),
            vec![
                OpenTag, Readonly, Class, Identifier, LBrace, RBrace, Readonly, LParen, RParen
            ]
        );
        // Binary-string prefix.
        assert_eq!(
            collect_kind_items("<?php b'x' B\"y\" b<<<E\nz\nE;\n$b"),
            vec![
                OpenTag,
                SingleQuotedString,
                DoubleQuotedString,
                Heredoc,
                Semicolon,
                Variable
            ]
        );
        // A heredoc inside {$...} of a heredoc with the same label.
        assert_eq!(
            collect_kind_items("<?php <<<A\n{$x[<<<A\ninner\nA]}\nA;"),
            vec![OpenTag, Heredoc, Semicolon]
        );
    }

    #[test]
    fn test_contextual_enum() {
        assert_eq!(
            collect_kind_items("<?php enum Suit {}"),
            vec![OpenTag, Enum, Identifier, LBrace, RBrace]
        );
        assert_eq!(
            collect_kind_items("<?php enum /* c */ Suit"),
            vec![OpenTag, Enum, Identifier]
        );
        assert_eq!(
            collect_kind_items("<?php class enum extends B"),
            vec![OpenTag, Class, Identifier, Extends, Identifier]
        );
        assert_eq!(
            collect_kind_items("<?php enum(); $enum"),
            vec![OpenTag, Identifier, LParen, RParen, Semicolon, Variable]
        );
    }

    #[test]
    fn test_yield_from() {
        assert_eq!(
            collect_text_items("<?php yield from gen(); yield $x; yield fromage;")[1],
            "yield from"
        );
        assert_eq!(
            collect_kind_items("<?php yield from gen(); yield $x; yield fromage;"),
            vec![
                OpenTag, YieldFrom, Identifier, LParen, RParen, Semicolon, Yield, Variable,
                Semicolon, Yield, Identifier, Semicolon
            ]
        );
    }

    #[test]
    fn test_halt_compiler_data_skipping() {
        let source_text = "<?php echo 1; __halt_compiler(); <?php $not_code '";
        assert_eq!(
            collect_kind_items(source_text),
            vec![
                OpenTag,
                Echo,
                IntLiteral,
                Semicolon,
                HaltCompiler,
                LParen,
                RParen,
                Semicolon,
                InlineHtml
            ]
        );
        assert!(lex_source(source_text.as_bytes()).error_items.is_empty());
        assert_lossless(source_text);
        // `?>` can end the statement.
        assert_eq!(
            collect_kind_items("<?php __halt_compiler() ?>x<?php"),
            vec![OpenTag, HaltCompiler, LParen, RParen, CloseTag, InlineHtml]
        );
    }

    #[test]
    fn test_unknown_byte_reporting() {
        let lex_result = lex_source(b"<?php \x01");
        assert_eq!(lex_result.error_items.len(), 1);
        assert!(
            lex_result
                .token_items
                .iter()
                .any(|each_token| each_token.token_kind == Error)
        );
    }

    #[test]
    fn test_lossless_mixed_input() {
        assert_lossless(
            "<html>\n<?php\nnamespace App\\Http;\n\nuse Foo\\{Bar, Baz};\n\n#[Route('/x')]\nfinal class A extends B {\n    /** @var int */\n    private ?int $x = 0x10;\n    public function f(int ...$a): static { return $this?->x ?? (float) .5e3; }\n}\n?>\n<p><?= \"hi {$a['b']}\" ?></p>\n",
        );
        assert_lossless("");
        assert_lossless("<?php 'unterminated");
        assert_lossless("<?php /* unterminated");
        assert_lossless("<?php <<<EOT\nno end");
    }
}
