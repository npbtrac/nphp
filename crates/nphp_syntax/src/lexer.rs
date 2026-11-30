//! A lossless PHP lexer.
//!
//! Every byte of the input belongs to exactly one token, including whitespace
//! and comments, so joining all token texts reproduces the source exactly.
//! That makes the lexer usable for formatters and IDE tooling as well as the
//! compiler.

use crate::token::{Span, Token, TokenKind, keyword};
use crate::version::PhpVersion;

/// A problem found while lexing. Lexing always continues after an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub span: Span,
    pub message: String,
}

pub struct LexResult {
    /// All tokens, ending with exactly one [`TokenKind::Eof`].
    pub tokens: Vec<Token>,
    pub errors: Vec<LexError>,
}

/// Lex a whole file as the latest supported PHP version.
pub fn lex(src: &[u8]) -> LexResult {
    lex_with(src, PhpVersion::LATEST)
}

/// Lex a whole file as a specific PHP version.
pub fn lex_with(src: &[u8], version: PhpVersion) -> LexResult {
    let mut lexer = Lexer::with_version(src, version);
    let mut tokens = Vec::with_capacity(src.len() / 4);
    loop {
        let token = lexer.next_token();
        tokens.push(token);
        if token.kind == TokenKind::Eof {
            break;
        }
    }
    LexResult {
        tokens,
        errors: lexer.errors,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Outside `<?php ... ?>`.
    Html,
    /// Inside PHP code.
    Php,
}

pub struct Lexer<'a> {
    src: &'a [u8],
    version: PhpVersion,
    pos: usize,
    mode: Mode,
    /// The last non-trivia token was `->` or `?->`, so the next word is a
    /// property or method name, never a keyword (`$obj->class`).
    after_arrow: bool,
    /// Progress through `__halt_compiler ( ) ;`. Once complete, the rest of
    /// the file is raw data (used by `.phar` archives such as Composer).
    halt: HaltState,
    /// How many `{$...}` string interpolations enclose this lexer.
    nesting: u32,
    errors: Vec<LexError>,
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

impl<'a> Lexer<'a> {
    pub fn new(src: &'a [u8]) -> Self {
        Self::with_version(src, PhpVersion::LATEST)
    }

    pub fn with_version(src: &'a [u8], version: PhpVersion) -> Self {
        Self {
            src,
            version,
            pos: 0,
            mode: Mode::Html,
            after_arrow: false,
            halt: HaltState::None,
            nesting: 0,
            errors: Vec::new(),
        }
    }

    /// A lexer that starts inside PHP code at byte `pos` instead of in HTML
    /// mode at the start. Used for code embedded in strings (`"{$a['b']}"`).
    pub fn in_php_at(src: &'a [u8], version: PhpVersion, pos: usize) -> Self {
        let mut lexer = Self::with_version(src, version);
        lexer.pos = pos;
        lexer.mode = Mode::Php;
        lexer
    }

    pub fn errors(&self) -> &[LexError] {
        &self.errors
    }

    pub fn next_token(&mut self) -> Token {
        let start = self.pos;
        if start >= self.src.len() {
            return Token::new(TokenKind::Eof, Span::new(start, start));
        }
        if self.halt == HaltState::Done {
            // Everything after `__halt_compiler();` is raw data. PHP's
            // `token_get_all()` reports it as inline HTML too.
            self.pos = self.src.len();
            return Token::new(TokenKind::InlineHtml, Span::new(start, self.pos));
        }
        let kind = match self.mode {
            Mode::Html => self.lex_html(),
            Mode::Php => self.lex_php(),
        };
        debug_assert!(self.pos > start, "lexer made no progress at byte {start}");
        if !kind.is_trivia() {
            self.after_arrow = matches!(kind, TokenKind::Arrow | TokenKind::NullsafeArrow);
            self.halt = match (self.halt, kind) {
                (_, TokenKind::HaltCompiler) => HaltState::Pending(0),
                // `?>` may stand in for the final `;`.
                (HaltState::Pending(2), TokenKind::Semicolon | TokenKind::CloseTag) => {
                    HaltState::Done
                }
                (HaltState::Pending(n), _) if n < 2 => HaltState::Pending(n + 1),
                (state, _) => state,
            };
        }
        Token::new(kind, Span::new(start, self.pos))
    }

    // ------------------------------------------------------------------
    // Helpers
    // ------------------------------------------------------------------

    fn peek(&self, offset: usize) -> Option<u8> {
        self.src.get(self.pos + offset).copied()
    }

    fn rest(&self) -> &'a [u8] {
        &self.src[self.pos..]
    }

    fn eat_while(&mut self, pred: impl Fn(u8) -> bool) {
        while self.pos < self.src.len() && pred(self.src[self.pos]) {
            self.pos += 1;
        }
    }

    fn error(&mut self, start: usize, message: impl Into<String>) {
        self.errors.push(LexError {
            span: Span::new(start, self.pos),
            message: message.into(),
        });
    }

    // ------------------------------------------------------------------
    // HTML mode
    // ------------------------------------------------------------------

    fn lex_html(&mut self) -> TokenKind {
        if let Some((kind, len)) = open_tag_at(self.rest()) {
            self.pos += len;
            self.mode = Mode::Php;
            return kind;
        }
        while self.pos < self.src.len() {
            if self.src[self.pos] == b'<' && open_tag_at(self.rest()).is_some() {
                break;
            }
            self.pos += 1;
        }
        TokenKind::InlineHtml
    }

    // ------------------------------------------------------------------
    // PHP mode
    // ------------------------------------------------------------------

    fn lex_php(&mut self) -> TokenKind {
        use TokenKind::*;
        let c = self.src[self.pos];
        match c {
            b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c => {
                self.eat_while(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c));
                Whitespace
            }
            b'#' if self.peek(1) == Some(b'[') => {
                self.pos += 2;
                AttributeStart
            }
            b'#' => self.line_comment(),
            b'/' if self.peek(1) == Some(b'/') => self.line_comment(),
            b'/' if self.peek(1) == Some(b'*') => self.block_comment(),
            b'?' if self.peek(1) == Some(b'>') => {
                self.pos += 2;
                // `?>` swallows one directly following newline.
                match (self.peek(0), self.peek(1)) {
                    (Some(b'\r'), Some(b'\n')) => self.pos += 2,
                    (Some(b'\n' | b'\r'), _) => self.pos += 1,
                    _ => {}
                }
                self.mode = Mode::Html;
                CloseTag
            }
            b'$' if self.peek(1).is_some_and(is_ident_start) => {
                self.pos += 1;
                self.eat_while(is_ident_continue);
                Variable
            }
            // Legacy binary-string prefix: b'...', b"...", b<<<EOT
            b'b' | b'B' if matches!(self.peek(1), Some(b'\'' | b'"')) => {
                self.pos += 1;
                let quote = self.src[self.pos];
                let kind = if quote == b'"' {
                    DoubleQuotedString
                } else {
                    SingleQuotedString
                };
                self.quoted(quote, kind)
            }
            b'b' | b'B' if self.rest()[1..].starts_with(b"<<<") => {
                self.pos += 1;
                match self.heredoc() {
                    Some(kind) => kind,
                    None => {
                        self.pos -= 1;
                        self.word()
                    }
                }
            }
            b'\'' => self.quoted(b'\'', SingleQuotedString),
            b'"' => self.quoted(b'"', DoubleQuotedString),
            b'`' => self.quoted(b'`', BacktickString),
            b'<' if self.rest().starts_with(b"<<<") => match self.heredoc() {
                Some(kind) => kind,
                None => self.operator(),
            },
            b'0'..=b'9' => self.number(),
            b'.' if self.peek(1).is_some_and(|b| b.is_ascii_digit()) => self.number(),
            b'(' => match self.cast() {
                Some(kind) => kind,
                None => {
                    self.pos += 1;
                    LParen
                }
            },
            b'\\' if self.peek(1).is_some_and(is_ident_start) => {
                self.pos += 1;
                self.name_segments();
                FullyQualifiedName
            }
            c if is_ident_start(c) => self.word(),
            _ => self.operator(),
        }
    }

    /// `//` or `#` comment, up to (not including) the newline or a `?>`.
    fn line_comment(&mut self) -> TokenKind {
        while let Some(b) = self.peek(0) {
            if b == b'\n' || b == b'\r' || (b == b'?' && self.peek(1) == Some(b'>')) {
                break;
            }
            self.pos += 1;
        }
        TokenKind::LineComment
    }

    fn block_comment(&mut self) -> TokenKind {
        let start = self.pos;
        // `/**` followed by whitespace is a doc comment; `/**/` is not.
        let is_doc =
            self.peek(2) == Some(b'*') && self.peek(3).is_some_and(|b| b.is_ascii_whitespace());
        self.pos += 2;
        match find(self.rest(), b"*/") {
            Some(i) => self.pos += i + 2,
            None => {
                self.pos = self.src.len();
                self.error(start, "unterminated comment");
            }
        }
        if is_doc {
            TokenKind::DocComment
        } else {
            TokenKind::BlockComment
        }
    }

    /// A quoted string ending at an unescaped `quote`.
    fn quoted(&mut self, quote: u8, kind: TokenKind) -> TokenKind {
        let start = self.pos;
        self.pos += 1;
        while let Some(b) = self.peek(0) {
            if b == b'\\' {
                self.pos = (self.pos + 2).min(self.src.len());
            } else if quote != b'\''
                && matches!((b, self.peek(1)), (b'{', Some(b'$')) | (b'$', Some(b'{')))
            {
                // `{$expr}` or `${expr}`: the code inside may contain quotes,
                // as in "{$a["key"]}", so skip it as PHP code.
                let brace = if b == b'{' { self.pos } else { self.pos + 1 };
                self.pos = self.end_of_braced_code(brace);
            } else {
                self.pos += 1;
                if b == quote {
                    return kind;
                }
            }
        }
        self.error(start, "unterminated string");
        kind
    }

    /// Given the position of a `{` that opens PHP code inside a string,
    /// returns the position just after its matching `}`.
    fn end_of_braced_code(&mut self, brace: usize) -> usize {
        if self.nesting >= MAX_STRING_NESTING {
            self.pos = self.src.len();
            self.error(brace, "strings are nested too deeply inside {$...}");
            return self.src.len();
        }
        let mut inner = Lexer::in_php_at(self.src, self.version, brace + 1);
        inner.nesting = self.nesting + 1;
        let mut depth = 1;
        loop {
            // Strings inside `{$...}` recurse back here.
            let token = crate::parser::grow_stack(|| inner.next_token());
            match token.kind {
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        return token.span.end as usize;
                    }
                }
                TokenKind::Eof => {
                    self.errors.append(&mut inner.errors);
                    return self.src.len();
                }
                _ => {}
            }
        }
    }

    /// `<<<LABEL`, `<<<"LABEL"` or `<<<'LABEL'`, through the closing label.
    /// Returns `None` (consuming nothing) if this is not a heredoc start.
    fn heredoc(&mut self) -> Option<TokenKind> {
        let s = self.src;
        let start = self.pos;
        let mut i = start + 3;
        while matches!(s.get(i), Some(b' ' | b'\t')) {
            i += 1;
        }
        let quote = match s.get(i) {
            Some(&q @ (b'\'' | b'"')) => {
                i += 1;
                Some(q)
            }
            _ => None,
        };
        if !s.get(i).copied().is_some_and(is_ident_start) {
            return None;
        }
        let label_start = i;
        while s.get(i).copied().is_some_and(is_ident_continue) {
            i += 1;
        }
        let label = &s[label_start..i];
        if let Some(q) = quote {
            if s.get(i) != Some(&q) {
                return None;
            }
            i += 1;
        }
        match s.get(i) {
            Some(b'\n') => i += 1,
            Some(b'\r') => {
                i += 1;
                if s.get(i) == Some(&b'\n') {
                    i += 1;
                }
            }
            _ => return None,
        }
        let is_nowdoc = quote == Some(b'\'');
        let kind = if is_nowdoc {
            TokenKind::Nowdoc
        } else {
            TokenKind::Heredoc
        };

        // The closing label sits at the start of a line, optionally indented
        // (PHP 7.3+), and must not be followed by an identifier character.
        // In a heredoc, code inside `{$...}` / `${...}` is skipped: it may
        // contain another heredoc with the same label.
        let mut line_start = i;
        loop {
            let mut j = line_start;
            while matches!(s.get(j), Some(b' ' | b'\t')) {
                j += 1;
            }
            if s[j..].starts_with(label)
                && !s
                    .get(j + label.len())
                    .copied()
                    .is_some_and(is_ident_continue)
            {
                self.pos = j + label.len();
                return Some(kind);
            }
            // Find the start of the next line.
            let mut k = line_start;
            loop {
                match s.get(k) {
                    None => {
                        self.pos = s.len();
                        self.error(start, "unterminated heredoc: missing closing label");
                        return Some(kind);
                    }
                    Some(b'\n') => {
                        line_start = k + 1;
                        break;
                    }
                    Some(b'\\') if !is_nowdoc && s.get(k + 1).is_some_and(|&b| b != b'\n') => {
                        k += 2
                    }
                    Some(b'{') if !is_nowdoc && s.get(k + 1) == Some(&b'$') => {
                        k = self.end_of_braced_code(k);
                    }
                    Some(b'$') if !is_nowdoc && s.get(k + 1) == Some(&b'{') => {
                        k = self.end_of_braced_code(k + 1);
                    }
                    Some(_) => k += 1,
                }
            }
        }
    }

    fn number(&mut self) -> TokenKind {
        if self.peek(0) == Some(b'0') {
            let radix: Option<fn(u8) -> bool> = match self.peek(1) {
                Some(b'x' | b'X') => Some(|b| b.is_ascii_hexdigit()),
                Some(b'b' | b'B') => Some(|b| matches!(b, b'0' | b'1')),
                Some(b'o' | b'O') => Some(|b| matches!(b, b'0'..=b'7')),
                _ => None,
            };
            if let Some(is_digit) = radix
                && self.peek(2).is_some_and(is_digit)
            {
                self.pos += 2;
                self.digits(is_digit);
                return TokenKind::IntLiteral;
            }
        }

        let is_digit = |b: u8| b.is_ascii_digit();
        let mut is_float = false;
        self.digits(is_digit);
        if self.peek(0) == Some(b'.') {
            is_float = true;
            self.pos += 1;
            self.digits(is_digit);
        }
        if matches!(self.peek(0), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(self.peek(1), Some(b'+' | b'-')));
            if self.peek(1 + sign).is_some_and(is_digit) {
                is_float = true;
                self.pos += 1 + sign;
                self.digits(is_digit);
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
    fn digits(&mut self, is_digit: fn(u8) -> bool) {
        let start = self.pos;
        while let Some(b) = self.peek(0) {
            let after_digit = self.pos > start;
            if is_digit(b) || (b == b'_' && after_digit && self.peek(1).is_some_and(is_digit)) {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    /// `(int)`, `( string )`, ... Returns `None` (consuming nothing) if the
    /// parenthesis is not a cast.
    fn cast(&mut self) -> Option<TokenKind> {
        use TokenKind::*;
        let s = self.src;
        let mut i = self.pos + 1;
        while matches!(s.get(i), Some(b' ' | b'\t')) {
            i += 1;
        }
        let word_start = i;
        while s.get(i).is_some_and(|b| b.is_ascii_alphabetic()) {
            i += 1;
        }
        let word = s[word_start..i].to_ascii_lowercase();
        while matches!(s.get(i), Some(b' ' | b'\t')) {
            i += 1;
        }
        if s.get(i) != Some(&b')') {
            return None;
        }
        let kind = match word.as_slice() {
            b"int" | b"integer" => IntCast,
            b"float" | b"double" => FloatCast,
            b"string" | b"binary" => StringCast,
            b"bool" | b"boolean" => BoolCast,
            b"array" => ArrayCast,
            b"object" => ObjectCast,
            b"unset" => UnsetCast,
            b"void" if self.version >= PhpVersion::Php85 => VoidCast,
            _ => return None,
        };
        self.pos = i + 1;
        Some(kind)
    }

    /// Consumes `Foo` and any following `\Bar` segments. Returns whether any
    /// `\` segments were found.
    fn name_segments(&mut self) -> bool {
        self.eat_while(is_ident_continue);
        let mut qualified = false;
        while self.peek(0) == Some(b'\\') && self.peek(1).is_some_and(is_ident_start) {
            self.pos += 1;
            self.eat_while(is_ident_continue);
            qualified = true;
        }
        qualified
    }

    /// An identifier, keyword, or qualified name.
    fn word(&mut self) -> TokenKind {
        let start = self.pos;
        if self.name_segments() {
            let text = &self.src[start..self.pos];
            let first = text.split(|&b| b == b'\\').next().unwrap_or_default();
            return if first.eq_ignore_ascii_case(b"namespace") {
                TokenKind::RelativeName
            } else {
                TokenKind::QualifiedName
            };
        }
        if self.after_arrow {
            return TokenKind::Identifier;
        }
        let text = &self.src[start..self.pos];
        if text.eq_ignore_ascii_case(b"enum") {
            return self.contextual_enum();
        }
        let Some(kind) = keyword(text) else {
            return TokenKind::Identifier;
        };
        let rest = self.rest();
        match kind {
            // `yield from` (with whitespace between) is one token.
            TokenKind::Yield => {
                let ws = rest.iter().take_while(|b| b.is_ascii_whitespace()).count();
                let after = &rest[ws..];
                if ws > 0
                    && after.len() > 4
                    && after[..4].eq_ignore_ascii_case(b"from")
                    && !is_ident_continue(after[4])
                {
                    self.pos += ws + 4;
                    TokenKind::YieldFrom
                } else {
                    TokenKind::Yield
                }
            }
            // PHP 8.4 asymmetric visibility: `private(set)` is one token.
            TokenKind::Public | TokenKind::Protected | TokenKind::Private
                if rest.len() >= 5 && rest[..5].eq_ignore_ascii_case(b"(set)") =>
            {
                self.pos += 5;
                match kind {
                    TokenKind::Public => TokenKind::PublicSet,
                    TokenKind::Protected => TokenKind::ProtectedSet,
                    _ => TokenKind::PrivateSet,
                }
            }
            _ => kind,
        }
    }

    /// `enum` is only a keyword when followed by whitespace or comments and
    /// then a name other than `extends`/`implements`, as in PHP's lexer.
    fn contextual_enum(&self) -> TokenKind {
        let s = self.src;
        let mut i = self.pos;
        loop {
            let before = i;
            while s.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
                i += 1;
            }
            let rest = &s[i..];
            if rest.starts_with(b"/*") {
                match find(&rest[2..], b"*/") {
                    Some(n) => i += n + 4,
                    None => return TokenKind::Identifier,
                }
            } else if rest.starts_with(b"//")
                || (rest.starts_with(b"#") && !rest.starts_with(b"#["))
            {
                i += rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
            }
            if i == before {
                break;
            }
        }
        let rest = &s[i..];
        let starts_with_ci =
            |w: &[u8]| rest.len() >= w.len() && rest[..w.len()].eq_ignore_ascii_case(w);
        if i == self.pos
            || starts_with_ci(b"extends")
            || starts_with_ci(b"implements")
            || !rest.first().copied().is_some_and(is_ident_start)
        {
            TokenKind::Identifier
        } else {
            TokenKind::Enum
        }
    }

    fn operator(&mut self) -> TokenKind {
        let rest = self.rest();
        for &(text, kind) in OPERATORS {
            if kind == TokenKind::PipeGreater && self.version < PhpVersion::Php85 {
                continue;
            }
            if rest.starts_with(text) {
                self.pos += text.len();
                return kind;
            }
        }
        // Unknown byte: report it and keep going.
        let start = self.pos;
        self.pos += 1;
        self.error(
            start,
            format!("unexpected character 0x{:02x}", self.src[start]),
        );
        TokenKind::Error
    }
}

/// Operators, longest first so the first match is the longest match.
const OPERATORS: &[(&[u8], TokenKind)] = {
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
fn open_tag_at(s: &[u8]) -> Option<(TokenKind, usize)> {
    if s.starts_with(b"<?=") {
        return Some((TokenKind::OpenTagWithEcho, 3));
    }
    if s.len() < 5 || !s[..5].eq_ignore_ascii_case(b"<?php") {
        return None;
    }
    let len = match (s.get(5), s.get(6)) {
        (None, _) => 5,
        (Some(b'\r'), Some(b'\n')) => 7,
        (Some(b' ' | b'\t' | b'\n' | b'\r'), _) => 6,
        _ => return None,
    };
    Some((TokenKind::OpenTag, len))
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b >= 0x80
}

fn is_ident_continue(b: u8) -> bool {
    is_ident_start(b) || b.is_ascii_digit()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::*;

    /// Non-trivia token kinds, without the final `Eof`.
    fn kinds(src: &str) -> Vec<TokenKind> {
        lex(src.as_bytes())
            .tokens
            .iter()
            .map(|t| t.kind)
            .filter(|k| !k.is_trivia() && *k != Eof)
            .collect()
    }

    fn texts(src: &str) -> Vec<String> {
        let res = lex(src.as_bytes());
        res.tokens
            .iter()
            .filter(|t| !t.kind.is_trivia() && t.kind != Eof)
            .map(|t| String::from_utf8_lossy(t.text(src.as_bytes())).into_owned())
            .collect()
    }

    fn assert_lossless(src: &str) {
        let res = lex(src.as_bytes());
        let mut pos = 0;
        let mut rebuilt = Vec::new();
        for t in &res.tokens {
            assert_eq!(t.span.start as usize, pos, "gap or overlap before {t:?}");
            pos = t.span.end as usize;
            rebuilt.extend_from_slice(t.text(src.as_bytes()));
        }
        assert_eq!(rebuilt, src.as_bytes());
        assert_eq!(res.tokens.last().unwrap().kind, Eof);
    }

    #[test]
    fn inline_html_and_tags() {
        assert_eq!(
            kinds("<h1><?php echo 1; ?></h1><?= $x ?>"),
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
        assert_eq!(kinds("<?phpx"), vec![InlineHtml]);
    }

    #[test]
    fn close_tag_swallows_one_newline() {
        let res = lex(b"<?php ?>\n\nhi");
        let close = res.tokens.iter().find(|t| t.kind == CloseTag).unwrap();
        assert_eq!(close.text(b"<?php ?>\n\nhi"), b"?>\n");
    }

    #[test]
    fn keywords_are_case_insensitive() {
        assert_eq!(
            kinds("<?php ECHO Function fOrEaCh"),
            vec![OpenTag, Echo, Function, Foreach]
        );
        assert_eq!(kinds("<?php die exit"), vec![OpenTag, Exit, Exit]);
    }

    #[test]
    fn keywords_after_arrow_are_identifiers() {
        assert_eq!(
            kinds("<?php $a->class ?-> list /* c */ -> echo"),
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
            kinds("<?php Foo::class"),
            vec![OpenTag, Identifier, DoubleColon, Class]
        );
    }

    #[test]
    fn names() {
        assert_eq!(
            kinds(r"<?php Foo\Bar \Foo\Bar namespace\Foo \strlen"),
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
    fn numbers() {
        assert_eq!(
            texts("<?php 42 0x1F 0b1010 0o17 017 1_000_000 1.5 .5 1. 1e10 2.5E-3 7e"),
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
            texts("<?php 1_000_ 1__0 0x_1 1.5_0"),
            vec!["<?php ", "1_000", "_", "1", "__0", "0", "x_1", "1.5_0"]
        );
        assert_eq!(
            texts("<?php 100._0 1e_2"),
            vec!["<?php ", "100.", "_0", "1", "e_2"]
        );
        assert_eq!(
            kinds("<?php 42 1.5 1e3 0xff"),
            vec![OpenTag, IntLiteral, FloatLiteral, FloatLiteral, IntLiteral]
        );
    }

    #[test]
    fn strings() {
        assert_eq!(
            texts(r#"<?php 'it\'s' "say \"hi\" $x" `ls`"#),
            vec!["<?php ", r"'it\'s'", r#""say \"hi\" $x""#, "`ls`"]
        );
        assert_eq!(
            texts(r#"<?php "a {$b["k"]} c ${d} {$e->f("}")}" 'x'"#),
            vec!["<?php ", r#""a {$b["k"]} c ${d} {$e->f("}")}""#, "'x'"]
        );
        let res = lex(b"<?php 'oops");
        assert_eq!(res.errors.len(), 1);
        assert_eq!(res.errors[0].message, "unterminated string");
    }

    #[test]
    fn heredoc_and_nowdoc() {
        let src = "<?php $a = <<<EOT\nHello $name\nEOT;\n$b = <<<'RAW'\n  raw $x\n  RAW;\n$c = <<<\"Q\"\nQ;";
        assert_eq!(
            kinds(src),
            vec![
                OpenTag, Variable, Eq, Heredoc, Semicolon, Variable, Eq, Nowdoc, Semicolon,
                Variable, Eq, Heredoc, Semicolon
            ]
        );
        // A label inside the body that continues as an identifier is not the end.
        assert_eq!(
            kinds("<?php <<<A\nAB\nA;"),
            vec![OpenTag, Heredoc, Semicolon]
        );
        assert_lossless(src);
    }

    #[test]
    fn casts() {
        assert_eq!(
            kinds("<?php (int)$a ( string ) $b (Boolean)$c (foo)"),
            vec![
                OpenTag, IntCast, Variable, StringCast, Variable, BoolCast, Variable, LParen,
                Identifier, RParen
            ]
        );
        // PHP 8.5 `(void)`; `(real)` was removed in PHP 8.0.
        assert_eq!(
            kinds("<?php (void) f(); (real)"),
            vec![
                OpenTag, VoidCast, Identifier, LParen, RParen, Semicolon, LParen, Identifier,
                RParen
            ]
        );
    }

    #[test]
    fn comments_and_attributes() {
        let res = lex(b"<?php // a ?> b");
        let k: Vec<_> = res.tokens.iter().map(|t| t.kind).collect();
        assert_eq!(k, vec![OpenTag, LineComment, CloseTag, InlineHtml, Eof]);

        let all = |s: &str| {
            lex(s.as_bytes())
                .tokens
                .iter()
                .map(|t| t.kind)
                .collect::<Vec<_>>()
        };
        assert_eq!(all("<?php /** doc */"), vec![OpenTag, DocComment, Eof]);
        assert_eq!(all("<?php /**/"), vec![OpenTag, BlockComment, Eof]);
        assert_eq!(all("<?php # hash"), vec![OpenTag, LineComment, Eof]);
        assert_eq!(
            kinds("<?php #[Attr]"),
            vec![OpenTag, AttributeStart, Identifier, RBracket]
        );
    }

    #[test]
    fn operators_use_longest_match() {
        assert_eq!(
            kinds("<?php $a ??= $b <=> $c ** 2 ... !== <<= ?? ->"),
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
        assert_eq!(kinds("<?php $$a"), vec![OpenTag, Dollar, Variable]);
    }

    #[test]
    fn php_8_4_and_8_5_syntax() {
        // Pipe operator (8.5).
        assert_eq!(
            kinds("<?php $x |> trim(...) || $y"),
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
            kinds("<?php public private(set) PROTECTED(SET) public (set) __PROPERTY__"),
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
            kinds("<?php readonly class A {} readonly ()"),
            vec![
                OpenTag, Readonly, Class, Identifier, LBrace, RBrace, Readonly, LParen, RParen
            ]
        );
        // Binary-string prefix.
        assert_eq!(
            kinds("<?php b'x' B\"y\" b<<<E\nz\nE;\n$b"),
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
            kinds("<?php <<<A\n{$x[<<<A\ninner\nA]}\nA;"),
            vec![OpenTag, Heredoc, Semicolon]
        );
    }

    #[test]
    fn php_8_5_tokens_are_not_recognized_in_8_4_mode() {
        let kinds84 = |src: &str| {
            lex_with(src.as_bytes(), PhpVersion::Php84)
                .tokens
                .iter()
                .map(|t| t.kind)
                .filter(|k| !k.is_trivia() && *k != Eof)
                .collect::<Vec<_>>()
        };
        assert_eq!(kinds84("<?php $x |> f(...)")[2..4], [Pipe, Gt]);
        assert_eq!(
            kinds84("<?php (void) f();")[1..4],
            [LParen, Identifier, RParen]
        );
    }

    #[test]
    fn contextual_enum() {
        assert_eq!(
            kinds("<?php enum Suit {}"),
            vec![OpenTag, Enum, Identifier, LBrace, RBrace]
        );
        assert_eq!(
            kinds("<?php enum /* c */ Suit"),
            vec![OpenTag, Enum, Identifier]
        );
        assert_eq!(
            kinds("<?php class enum extends B"),
            vec![OpenTag, Class, Identifier, Extends, Identifier]
        );
        assert_eq!(
            kinds("<?php enum(); $enum"),
            vec![OpenTag, Identifier, LParen, RParen, Semicolon, Variable]
        );
    }

    #[test]
    fn yield_from() {
        assert_eq!(
            texts("<?php yield from gen(); yield $x; yield fromage;")[1],
            "yield from"
        );
        assert_eq!(
            kinds("<?php yield from gen(); yield $x; yield fromage;"),
            vec![
                OpenTag, YieldFrom, Identifier, LParen, RParen, Semicolon, Yield, Variable,
                Semicolon, Yield, Identifier, Semicolon
            ]
        );
    }

    #[test]
    fn halt_compiler_data_is_not_lexed() {
        let src = "<?php echo 1; __halt_compiler(); <?php $not_code '";
        assert_eq!(
            kinds(src),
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
        assert!(lex(src.as_bytes()).errors.is_empty());
        assert_lossless(src);
        // `?>` can end the statement.
        assert_eq!(
            kinds("<?php __halt_compiler() ?>x<?php"),
            vec![OpenTag, HaltCompiler, LParen, RParen, CloseTag, InlineHtml]
        );
    }

    #[test]
    fn unknown_bytes_are_reported() {
        let res = lex(b"<?php \x01");
        assert_eq!(res.errors.len(), 1);
        assert!(res.tokens.iter().any(|t| t.kind == Error));
    }

    #[test]
    fn lossless_on_mixed_input() {
        assert_lossless(
            "<html>\n<?php\nnamespace App\\Http;\n\nuse Foo\\{Bar, Baz};\n\n#[Route('/x')]\nfinal class A extends B {\n    /** @var int */\n    private ?int $x = 0x10;\n    public function f(int ...$a): static { return $this?->x ?? (float) .5e3; }\n}\n?>\n<p><?= \"hi {$a['b']}\" ?></p>\n",
        );
        assert_lossless("");
        assert_lossless("<?php 'unterminated");
        assert_lossless("<?php /* unterminated");
        assert_lossless("<?php <<<EOT\nno end");
    }
}
