//! A hand-written recursive-descent parser for PHP 8.5 and newer.
//!
//! - Statements and declarations: [`stmt`] and [`class`].
//! - Expressions use precedence climbing ("Pratt parsing"): [`expr`].
//! - String interpolation (`"Hi $name"`, heredocs): [`string`].
//!
//! The parser never stops at the first error. It records the error, skips
//! ahead to a likely statement boundary and keeps going, so one mistake
//! doesn't hide the rest of the file's problems.

mod class;
mod expr;
mod stmt;
mod string;

use crate::ast::{Attribute, Bytes, File, Ident, Name, NameKind, Param, Type};
use crate::lexer::{LexError, lex_with};
use crate::token::{Span, Token, TokenKind};
use crate::version::PhpVersion;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub span: Span,
    pub message: String,
}

impl From<LexError> for ParseError {
    fn from(e: LexError) -> Self {
        ParseError {
            span: e.span,
            message: e.message,
        }
    }
}

#[derive(Debug)]
pub struct ParseResult {
    pub file: File,
    /// Lexer and parser errors, in source order.
    pub errors: Vec<ParseError>,
}

/// Parses a file as the latest supported PHP version.
pub fn parse(src: &[u8]) -> ParseResult {
    parse_with(src, PhpVersion::LATEST)
}

/// Parses a file as a specific PHP version.
pub fn parse_with(src: &[u8], version: PhpVersion) -> ParseResult {
    let lexed = lex_with(src, version);
    let mut parser = Parser::new(src, version, &lexed.tokens);
    let stmts = parser.file();
    let mut errors: Vec<ParseError> = lexed.errors.into_iter().map(ParseError::from).collect();
    errors.append(&mut parser.errors);
    errors.sort_by_key(|e| e.span.start);
    ParseResult {
        file: File { stmts },
        errors,
    }
}

pub(crate) struct Parser<'a> {
    src: &'a [u8],
    version: PhpVersion,
    /// Tokens without whitespace, comments or `<?php`. Always ends in `Eof`.
    tokens: Vec<Token>,
    /// The doc comment (`/** ... */`) directly before each token, if any.
    docs: Vec<Option<Span>>,
    pos: usize,
    /// End of the previous token, for computing node spans.
    prev_end: u32,
    errors: Vec<ParseError>,
    /// Current nesting of statements and expressions; see [`MAX_DEPTH`].
    depth: u32,
    /// How many statement bodies (`{ }`, `if (...) stmt`, ...) enclose the
    /// current statement. `const`, `use` and `namespace` need 0.
    body_depth: u32,
    /// Set just before parsing an expression where a bare `list(...)` may
    /// appear without `=` (foreach targets, nested destructuring).
    bare_list_ok: bool,
    /// Set just before parsing an expression where PHP 8.5's `(void)` may
    /// appear (expression statements, `for` clauses).
    void_ok: bool,
    /// While reading a heredoc body: whether its closing marker is
    /// indented with tabs (else spaces).
    indent_uses_tabs: bool,
}

/// The deepest nesting the parser accepts, chosen to match PHP: its parser
/// has a 10,000-entry stack, so it accepts 9,993 nested `[` or `(` and
/// rejects 9,994 ("memory exhausted"). nphp counts depth slightly
/// differently, so for chains of unary operators it is one level stricter.
/// The parser's own stack grows on demand (see [`grow_stack`]), so reaching
/// this limit is an error, never a crash.
pub(crate) const MAX_DEPTH: u32 = 9996;

/// Runs `f`, first moving to a fresh heap-allocated stack segment if less
/// than 128 KiB of stack is left. Deeply nested input recurses deeply.
pub(crate) fn grow_stack<R>(f: impl FnOnce() -> R) -> R {
    stacker::maybe_grow(128 * 1024, 4 * 1024 * 1024, f)
}

impl<'a> Parser<'a> {
    fn new(src: &'a [u8], version: PhpVersion, all_tokens: &[Token]) -> Self {
        let mut tokens = Vec::with_capacity(all_tokens.len() / 2);
        let mut docs = Vec::with_capacity(all_tokens.len() / 2);
        let mut pending_doc = None;
        for &token in all_tokens {
            match token.kind {
                TokenKind::DocComment => pending_doc = Some(token.span),
                TokenKind::Whitespace | TokenKind::LineComment | TokenKind::BlockComment => {}
                TokenKind::OpenTag => {}
                _ => {
                    tokens.push(token);
                    docs.push(pending_doc.take());
                }
            }
        }
        Self::from_tokens(src, version, tokens, docs)
    }

    /// A parser over an already-filtered token list ending in `Eof`. Used
    /// for code embedded in strings.
    fn from_tokens(
        src: &'a [u8],
        version: PhpVersion,
        tokens: Vec<Token>,
        docs: Vec<Option<Span>>,
    ) -> Self {
        debug_assert_eq!(tokens.last().map(|t| t.kind), Some(TokenKind::Eof));
        let prev_end = tokens.first().map_or(0, |t| t.span.start);
        Parser {
            src,
            version,
            tokens,
            docs,
            pos: 0,
            prev_end,
            errors: Vec::new(),
            depth: 0,
            body_depth: 0,
            bare_list_ok: false,
            void_ok: false,
            indent_uses_tabs: false,
        }
    }

    /// Enters one nesting level. Returns `false` (after reporting an error
    /// and skipping the rest of the input) when the input is nested too
    /// deeply. Each successful call must be paired with [`Self::leave`].
    fn enter(&mut self) -> bool {
        if self.depth >= MAX_DEPTH {
            let span = self.tok().span;
            self.error(
                span,
                format!("code is nested too deeply (more than {MAX_DEPTH} levels)"),
            );
            // Give up on the rest of the file: every enclosing level will
            // now see the end of input and unwind quickly.
            self.pos = self.tokens.len() - 1;
            return false;
        }
        self.depth += 1;
        true
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    // ------------------------------------------------------------------
    // Token cursor
    // ------------------------------------------------------------------

    fn tok(&self) -> Token {
        self.tokens[self.pos]
    }

    fn peek(&self) -> TokenKind {
        self.tokens[self.pos].kind
    }

    fn peek_at(&self, n: usize) -> TokenKind {
        self.tokens
            .get(self.pos + n)
            .map_or(TokenKind::Eof, |t| t.kind)
    }

    fn at(&self, kind: TokenKind) -> bool {
        self.peek() == kind
    }

    fn bump(&mut self) -> Token {
        let token = self.tokens[self.pos];
        if token.kind != TokenKind::Eof {
            self.pos += 1;
            self.prev_end = token.span.end;
        }
        token
    }

    fn eat(&mut self, kind: TokenKind) -> bool {
        if self.at(kind) {
            self.bump();
            true
        } else {
            false
        }
    }

    /// Consumes `kind` or reports an error (without consuming anything).
    fn expect(&mut self, kind: TokenKind, what: &str) -> bool {
        if self.eat(kind) {
            true
        } else {
            self.error_expected(what);
            false
        }
    }

    fn text(&self, token: Token) -> &'a [u8] {
        &self.src[token.span.range()]
    }

    /// Start offset of the current token.
    fn start(&self) -> u32 {
        self.tok().span.start
    }

    /// Span from `start` to the end of the last consumed token.
    fn span_from(&self, start: u32) -> Span {
        Span {
            start,
            end: self.prev_end.max(start),
        }
    }

    fn doc_comment(&self) -> Option<Bytes> {
        self.docs[self.pos].map(|span| Bytes::from(&self.src[span.range()]))
    }

    // ------------------------------------------------------------------
    // Errors and recovery
    // ------------------------------------------------------------------

    fn error(&mut self, span: Span, message: impl Into<String>) {
        // Avoid piling up several errors at the same spot.
        if self
            .errors
            .last()
            .is_some_and(|e| e.span.start == span.start)
        {
            return;
        }
        self.errors.push(ParseError {
            span,
            message: message.into(),
        });
    }

    fn error_expected(&mut self, what: &str) {
        let token = self.tok();
        let found = self.describe(token);
        self.error(
            token.span,
            format!("syntax error: expected {what}, found {found}"),
        );
    }

    fn describe(&self, token: Token) -> String {
        match token.kind {
            TokenKind::Eof => "end of file".into(),
            TokenKind::InlineHtml => "inline HTML".into(),
            _ => {
                let text = String::from_utf8_lossy(self.text(token));
                let short: String = text.chars().take(30).collect();
                if short.len() < text.len() {
                    format!("'{short}...'")
                } else {
                    format!("'{short}'")
                }
            }
        }
    }

    /// Skips to just after the next `;` (or before `}` / end of file) at the
    /// current nesting level. Always consumes at least one token unless at a
    /// boundary, so the caller is guaranteed to make progress.
    fn recover_to_statement_end(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                TokenKind::Eof => return,
                TokenKind::Semicolon | TokenKind::CloseTag if depth == 0 => {
                    self.bump();
                    return;
                }
                TokenKind::RBrace if depth == 0 => return,
                TokenKind::LBrace | TokenKind::LParen | TokenKind::LBracket => depth += 1,
                TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket => {
                    depth = depth.saturating_sub(1)
                }
                _ => {}
            }
            self.bump();
        }
    }

    // ------------------------------------------------------------------
    // Names
    // ------------------------------------------------------------------

    fn ident_from(&self, token: Token) -> Ident {
        Ident {
            name: Bytes::from(self.text(token)),
            span: token.span,
        }
    }

    /// A plain identifier such as a function or class name.
    fn ident(&mut self, what: &str) -> Ident {
        if self.at(TokenKind::Identifier) {
            let token = self.bump();
            self.ident_from(token)
        } else {
            self.error_expected(what);
            Ident {
                name: Bytes::default(),
                span: self.tok().span,
            }
        }
    }

    /// An identifier or a reserved word: method, constant, enum case and
    /// named-argument names may be keywords (`Foo::list()`, `case Default`).
    fn ident_or_keyword(&mut self, what: &str) -> Ident {
        if self.at(TokenKind::Identifier) || self.peek().is_keyword() {
            let token = self.bump();
            self.ident_from(token)
        } else {
            self.error_expected(what);
            Ident {
                name: Bytes::default(),
                span: self.tok().span,
            }
        }
    }

    fn at_name(&self) -> bool {
        matches!(
            self.peek(),
            TokenKind::Identifier
                | TokenKind::QualifiedName
                | TokenKind::FullyQualifiedName
                | TokenKind::RelativeName
        )
    }

    fn name_from(&self, token: Token) -> Name {
        let kind = match token.kind {
            TokenKind::QualifiedName => NameKind::Qualified,
            TokenKind::FullyQualifiedName => NameKind::FullyQualified,
            TokenKind::RelativeName => NameKind::Relative,
            _ => NameKind::Unqualified,
        };
        Name {
            kind,
            text: Bytes::from(self.text(token)),
            span: token.span,
        }
    }

    /// A class, function or constant name.
    fn name(&mut self, what: &str) -> Name {
        if self.at_name() {
            let token = self.bump();
            self.name_from(token)
        } else {
            self.error_expected(what);
            Name {
                kind: NameKind::Unqualified,
                text: Bytes::default(),
                span: self.tok().span,
            }
        }
    }

    fn name_list(&mut self, what: &str) -> Vec<Name> {
        let mut names = vec![self.name(what)];
        while self.eat(TokenKind::Comma) {
            names.push(self.name(what));
        }
        names
    }

    // ------------------------------------------------------------------
    // Types
    // ------------------------------------------------------------------

    fn at_type_start(&self) -> bool {
        self.at_name()
            || matches!(
                self.peek(),
                TokenKind::Question
                    | TokenKind::LParen
                    | TokenKind::Array
                    | TokenKind::Callable
                    | TokenKind::Static
            )
    }

    /// A parameter or property type, where `static` is not allowed.
    fn type_decl(&mut self) -> Type {
        let start = self.pos;
        let ty = self.type_decl_any();
        if let Some(token) = self.tokens[start..self.pos]
            .iter()
            .find(|t| t.kind == TokenKind::Static)
        {
            self.error(
                token.span,
                "syntax error: 'static' can only be used as a return type",
            );
        }
        ty
    }

    /// `?T`, `A|B`, `A&B`, `(A&B)|null`, including `static` (allowed in
    /// return types and class constant types).
    fn type_decl_any(&mut self) -> Type {
        if self.eat(TokenKind::Question) {
            return Type::Nullable(Box::new(self.single_type()));
        }
        let first = self.type_atom();
        if self.at(TokenKind::Pipe) {
            let mut types = vec![first];
            while self.eat(TokenKind::Pipe) {
                types.push(self.type_atom());
            }
            return Type::Union(types);
        }
        if self.at_intersection_amp() {
            let mut types = vec![first];
            while self.at_intersection_amp() {
                self.bump();
                types.push(self.single_type());
            }
            return Type::Intersection(types);
        }
        first
    }

    /// In `A&B $x` the `&` joins types; in `A &$x` or `A &...$x` it marks a
    /// by-reference parameter.
    fn at_intersection_amp(&self) -> bool {
        self.at(TokenKind::Amp)
            && !matches!(self.peek_at(1), TokenKind::Variable | TokenKind::Ellipsis)
    }

    fn type_atom(&mut self) -> Type {
        if self.eat(TokenKind::LParen) {
            let mut types = vec![self.single_type()];
            while self.eat(TokenKind::Amp) {
                types.push(self.single_type());
            }
            self.expect(TokenKind::RParen, "')'");
            return Type::Intersection(types);
        }
        self.single_type()
    }

    fn single_type(&mut self) -> Type {
        if matches!(
            self.peek(),
            TokenKind::Array | TokenKind::Callable | TokenKind::Static
        ) {
            let token = self.bump();
            return Type::Named(Name {
                kind: NameKind::Unqualified,
                text: Bytes::from(self.text(token)),
                span: token.span,
            });
        }
        Type::Named(self.name("a type"))
    }

    fn optional_return_type(&mut self) -> Option<Type> {
        self.eat(TokenKind::Colon).then(|| self.type_decl_any())
    }

    // ------------------------------------------------------------------
    // Attributes and parameters
    // ------------------------------------------------------------------

    /// Zero or more `#[...]` groups.
    fn attributes(&mut self) -> Vec<Attribute> {
        let mut attrs = Vec::new();
        while self.eat(TokenKind::AttributeStart) {
            loop {
                if self.at(TokenKind::RBracket) {
                    break;
                }
                let start = self.start();
                let name = self.name("an attribute name");
                let args = if self.at(TokenKind::LParen) {
                    match self.args() {
                        crate::ast::Args::List(args) => args,
                        crate::ast::Args::FirstClassCallable => {
                            self.error(
                                self.span_from(start),
                                "attribute arguments cannot be '...'",
                            );
                            Vec::new()
                        }
                    }
                } else {
                    Vec::new()
                };
                attrs.push(Attribute {
                    name,
                    args,
                    span: self.span_from(start),
                });
                if !self.eat(TokenKind::Comma) {
                    break;
                }
            }
            if !self.expect(TokenKind::RBracket, "']' to close the attribute") {
                self.recover_to_statement_end();
            }
        }
        attrs
    }

    /// `(` params `)`
    fn params(&mut self) -> Vec<Param> {
        let mut params = Vec::new();
        if !self.expect(TokenKind::LParen, "'(' to start the parameter list") {
            return params;
        }
        while !self.at(TokenKind::RParen) && !self.at(TokenKind::Eof) {
            let before = self.pos;
            params.push(self.param());
            if !self.eat(TokenKind::Comma) {
                break;
            }
            if self.pos == before {
                break;
            }
        }
        if !self.expect(TokenKind::RParen, "')' to end the parameter list") {
            // Skip the rest of a broken parameter list.
            while !matches!(
                self.peek(),
                TokenKind::RParen | TokenKind::LBrace | TokenKind::Eof
            ) {
                self.bump();
            }
            self.eat(TokenKind::RParen);
        }
        params
    }

    fn param(&mut self) -> Param {
        let start = self.start();
        let attributes = self.attributes();
        let var_token = self.tok();
        let modifiers = self.modifiers();
        // PHP's parser accepts any member modifier here and leaves invalid
        // ones (`static`, `abstract`) to the compiler, except `var`.
        if modifiers.is_var {
            self.error(
                var_token.span,
                "syntax error: unexpected 'var' in a parameter list",
            );
        }
        let ty = (!matches!(
            self.peek(),
            TokenKind::Amp | TokenKind::Ellipsis | TokenKind::Variable
        ))
        .then(|| self.type_decl());
        let by_ref = self.eat(TokenKind::Amp);
        let variadic = self.eat(TokenKind::Ellipsis);
        let name = self.variable_ident("a parameter name like $value");
        let default = self.eat(TokenKind::Eq).then(|| self.expr());
        let hooks = if self.at(TokenKind::LBrace) {
            self.property_hooks()
        } else {
            Vec::new()
        };
        Param {
            attributes,
            modifiers,
            ty,
            by_ref,
            variadic,
            name,
            default,
            hooks,
            span: self.span_from(start),
        }
    }

    /// `$name` as an identifier without the `$`.
    fn variable_ident(&mut self, what: &str) -> Ident {
        if self.at(TokenKind::Variable) {
            let token = self.bump();
            Ident {
                name: Bytes::from(&self.text(token)[1..]),
                span: token.span,
            }
        } else {
            self.error_expected(what);
            Ident {
                name: Bytes::default(),
                span: self.tok().span,
            }
        }
    }

    /// Ends a statement: `;`, or `?>` which acts as one.
    fn expect_semicolon(&mut self) {
        if self.eat(TokenKind::Semicolon) || self.eat(TokenKind::CloseTag) {
            return;
        }
        if self.at(TokenKind::Eof) {
            // PHP requires the `;`, but a missing one at end of file is a
            // clear, single error.
            self.error_expected("';'");
            return;
        }
        self.error_expected("';'");
        self.recover_to_statement_end();
    }
}

#[cfg(test)]
mod tests;
