//! A hand-written recursive-descent parser for PHP 8.5 and newer.
//!
//! - Statements and declarations: [`stmt`] and [`class`].
//! - Expressions use precedence climbing ("Pratt parsing"): [`expr`].
//! - String interpolation (`"Hi $name"`, heredocs): [`string`].
//!
//! The parser never stops at the first error. It records the error, skips
//! ahead to a likely statement boundary and keeps going, so one mistake
//! doesn't hide the rest of the file's problems.

mod class_parser;
mod expr_parser;
mod stmt_parser;
mod string_parser;

use crate::php_lexer::{LexError, lex_source_with_version};
use crate::php_token::{PhpToken, SourceSpan, TokenKind};
use crate::php_version::PhpVersion;
use crate::syntax_tree::{
    AttributeNode, ByteString, IdentNode, NameKind, NameNode, ParamNode, SourceFile, TypeNode,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub source_span: SourceSpan,
    pub error_message: String,
}

impl From<LexError> for ParseError {
    fn from(e: LexError) -> Self {
        ParseError {
            source_span: e.source_span,
            error_message: e.error_message,
        }
    }
}

#[derive(Debug)]
pub struct ParseResult {
    pub source_file: SourceFile,
    /// Lexer and parser errors, in source order.
    pub error_items: Vec<ParseError>,
}

/// Parses a file as the latest supported PHP version.
pub fn parse_source(src: &[u8]) -> ParseResult {
    parse_source_with_version(src, PhpVersion::LATEST_VERSION)
}

/// Parses a file as a specific PHP version.
pub fn parse_source_with_version(src: &[u8], version: PhpVersion) -> ParseResult {
    let lexed = lex_source_with_version(src, version);
    let mut parser = PhpParser::new(src, version, &lexed.token_items);
    let stmts = parser.parse_top_level_items();
    let mut errors: Vec<ParseError> = lexed
        .error_items
        .into_iter()
        .map(ParseError::from)
        .collect();
    errors.append(&mut parser.error_items);
    errors.sort_by_key(|e| e.source_span.start_offset);
    ParseResult {
        source_file: SourceFile { stmt_items: stmts },
        error_items: errors,
    }
}

pub(crate) struct PhpParser<'a> {
    source_bytes: &'a [u8],
    php_version: PhpVersion,
    /// Tokens without whitespace, comments or `<?php`. Always ends in `Eof`.
    token_items: Vec<PhpToken>,
    /// The doc comment (`/** ... */`) directly before each token, if any.
    doc_comment_items: Vec<Option<SourceSpan>>,
    token_index: usize,
    /// End of the previous token, for computing node spans.
    prev_end: u32,
    error_items: Vec<ParseError>,
    /// Current nesting of statements and expressions; see [`MAX_DEPTH`].
    nesting_depth: u32,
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
pub(crate) const MAX_NESTING_DEPTH: u32 = 9996;

/// Runs `f`, first moving to a fresh heap-allocated stack segment if less
/// than 128 KiB of stack is left. Deeply nested input recurses deeply.
pub(crate) fn grow_stack<R>(f: impl FnOnce() -> R) -> R {
    stacker::maybe_grow(128 * 1024, 4 * 1024 * 1024, f)
}

impl<'a> PhpParser<'a> {
    fn new(src: &'a [u8], version: PhpVersion, all_tokens: &[PhpToken]) -> Self {
        let mut tokens = Vec::with_capacity(all_tokens.len() / 2);
        let mut docs = Vec::with_capacity(all_tokens.len() / 2);
        let mut pending_doc = None;
        for &token in all_tokens {
            match token.token_kind {
                TokenKind::DocComment => pending_doc = Some(token.source_span),
                TokenKind::Whitespace | TokenKind::LineComment | TokenKind::BlockComment => {}
                TokenKind::OpenTag => {}
                _ => {
                    tokens.push(token);
                    docs.push(pending_doc.take());
                }
            }
        }
        Self::create_from_token_items(src, version, tokens, docs)
    }

    /// A parser over an already-filtered token list ending in `Eof`. Used
    /// for code embedded in strings.
    fn create_from_token_items(
        source_bytes: &'a [u8],
        php_version: PhpVersion,
        token_items: Vec<PhpToken>,
        doc_comment_items: Vec<Option<SourceSpan>>,
    ) -> Self {
        debug_assert_eq!(
            token_items.last().map(|t| t.token_kind),
            Some(TokenKind::Eof)
        );
        let prev_end = token_items
            .first()
            .map_or(0, |t| t.source_span.start_offset);
        PhpParser {
            source_bytes,
            php_version,
            token_items,
            doc_comment_items,
            token_index: 0,
            prev_end,
            error_items: Vec::new(),
            nesting_depth: 0,
            body_depth: 0,
            bare_list_ok: false,
            void_ok: false,
            indent_uses_tabs: false,
        }
    }

    /// Enters one nesting level. Returns `false` (after reporting an error
    /// and skipping the rest of the input) when the input is nested too
    /// deeply. Each successful call must be paired with [`Self::leave`].
    fn enter_nesting(&mut self) -> bool {
        if self.nesting_depth >= MAX_NESTING_DEPTH {
            let span = self.get_current_token().source_span;
            self.report_error(
                span,
                format!("code is nested too deeply (more than {MAX_NESTING_DEPTH} levels)"),
            );
            // Give up on the rest of the file: every enclosing level will
            // now see the end of input and unwind quickly.
            self.token_index = self.token_items.len() - 1;
            return false;
        }
        self.nesting_depth += 1;
        true
    }

    fn leave_nesting(&mut self) {
        self.nesting_depth -= 1;
    }

    // ------------------------------------------------------------------
    // Token cursor
    // ------------------------------------------------------------------

    fn get_current_token(&self) -> PhpToken {
        self.token_items[self.token_index]
    }

    fn peek_kind(&self) -> TokenKind {
        self.token_items[self.token_index].token_kind
    }

    fn peek_kind_at(&self, n: usize) -> TokenKind {
        self.token_items
            .get(self.token_index + n)
            .map_or(TokenKind::Eof, |t| t.token_kind)
    }

    fn is_at_kind(&self, kind: TokenKind) -> bool {
        self.peek_kind() == kind
    }

    fn bump_token(&mut self) -> PhpToken {
        let token = self.token_items[self.token_index];
        if token.token_kind != TokenKind::Eof {
            self.token_index += 1;
            self.prev_end = token.source_span.end_offset;
        }
        token
    }

    fn eat_kind(&mut self, kind: TokenKind) -> bool {
        if self.is_at_kind(kind) {
            self.bump_token();
            true
        } else {
            false
        }
    }

    /// Consumes `kind` or reports an error (without consuming anything).
    fn expect_kind(&mut self, kind: TokenKind, what: &str) -> bool {
        if self.eat_kind(kind) {
            true
        } else {
            self.report_expected(what);
            false
        }
    }

    fn get_token_text(&self, token: PhpToken) -> &'a [u8] {
        &self.source_bytes[token.source_span.get_byte_range()]
    }

    /// Start offset of the current token.
    fn get_start_offset(&self) -> u32 {
        self.get_current_token().source_span.start_offset
    }

    /// Span from `start` to the end of the last consumed token.
    fn make_span_from(&self, start: u32) -> SourceSpan {
        SourceSpan {
            start_offset: start,
            end_offset: self.prev_end.max(start),
        }
    }

    fn find_doc_comment(&self) -> Option<ByteString> {
        self.doc_comment_items[self.token_index]
            .map(|span| ByteString::from(&self.source_bytes[span.get_byte_range()]))
    }

    // ------------------------------------------------------------------
    // Errors and recovery
    // ------------------------------------------------------------------

    fn report_error(&mut self, span: SourceSpan, message: impl Into<String>) {
        // Avoid piling up several errors at the same spot.
        if self
            .error_items
            .last()
            .is_some_and(|e| e.source_span.start_offset == span.start_offset)
        {
            return;
        }
        self.error_items.push(ParseError {
            source_span: span,
            error_message: message.into(),
        });
    }

    fn report_expected(&mut self, what: &str) {
        let token = self.get_current_token();
        let found = self.describe_token(token);
        self.report_error(
            token.source_span,
            format!("syntax error: expected {what}, found {found}"),
        );
    }

    fn describe_token(&self, token: PhpToken) -> String {
        match token.token_kind {
            TokenKind::Eof => "end of file".into(),
            TokenKind::InlineHtml => "inline HTML".into(),
            _ => {
                let text = String::from_utf8_lossy(self.get_token_text(token));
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
            match self.peek_kind() {
                TokenKind::Eof => return,
                TokenKind::Semicolon | TokenKind::CloseTag if depth == 0 => {
                    self.bump_token();
                    return;
                }
                TokenKind::RBrace if depth == 0 => return,
                TokenKind::LBrace | TokenKind::LParen | TokenKind::LBracket => depth += 1,
                TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket => {
                    depth = depth.saturating_sub(1)
                }
                _ => {}
            }
            self.bump_token();
        }
    }

    // ------------------------------------------------------------------
    // Names
    // ------------------------------------------------------------------

    fn make_ident_from(&self, token: PhpToken) -> IdentNode {
        IdentNode {
            name_text: ByteString::from(self.get_token_text(token)),
            source_span: token.source_span,
        }
    }

    /// A plain identifier such as a function or class name.
    fn parse_ident(&mut self, what: &str) -> IdentNode {
        if self.is_at_kind(TokenKind::Identifier) {
            let token = self.bump_token();
            self.make_ident_from(token)
        } else {
            self.report_expected(what);
            IdentNode {
                name_text: ByteString::default(),
                source_span: self.get_current_token().source_span,
            }
        }
    }

    /// An identifier or a reserved word: method, constant, enum case and
    /// named-argument names may be keywords (`Foo::list()`, `case Default`).
    fn parse_ident_or_keyword(&mut self, what: &str) -> IdentNode {
        if self.is_at_kind(TokenKind::Identifier) || self.peek_kind().is_keyword() {
            let token = self.bump_token();
            self.make_ident_from(token)
        } else {
            self.report_expected(what);
            IdentNode {
                name_text: ByteString::default(),
                source_span: self.get_current_token().source_span,
            }
        }
    }

    fn is_at_name(&self) -> bool {
        matches!(
            self.peek_kind(),
            TokenKind::Identifier
                | TokenKind::QualifiedName
                | TokenKind::FullyQualifiedName
                | TokenKind::RelativeName
        )
    }

    fn make_name_from(&self, token: PhpToken) -> NameNode {
        let kind = match token.token_kind {
            TokenKind::QualifiedName => NameKind::Qualified,
            TokenKind::FullyQualifiedName => NameKind::FullyQualified,
            TokenKind::RelativeName => NameKind::Relative,
            _ => NameKind::Unqualified,
        };
        NameNode {
            name_kind: kind,
            name_text: ByteString::from(self.get_token_text(token)),
            source_span: token.source_span,
        }
    }

    /// A class, function or constant name.
    fn parse_name(&mut self, what: &str) -> NameNode {
        if self.is_at_name() {
            let token = self.bump_token();
            self.make_name_from(token)
        } else {
            self.report_expected(what);
            NameNode {
                name_kind: NameKind::Unqualified,
                name_text: ByteString::default(),
                source_span: self.get_current_token().source_span,
            }
        }
    }

    fn parse_name_items(&mut self, what: &str) -> Vec<NameNode> {
        let mut names = vec![self.parse_name(what)];
        while self.eat_kind(TokenKind::Comma) {
            names.push(self.parse_name(what));
        }
        names
    }

    // ------------------------------------------------------------------
    // Types
    // ------------------------------------------------------------------

    fn is_at_type_start(&self) -> bool {
        self.is_at_name()
            || matches!(
                self.peek_kind(),
                TokenKind::Question
                    | TokenKind::LParen
                    | TokenKind::Array
                    | TokenKind::Callable
                    | TokenKind::Static
            )
    }

    /// A parameter or property type, where `static` is not allowed.
    fn parse_type_decl(&mut self) -> TypeNode {
        let start = self.token_index;
        let ty = self.parse_any_type_decl();
        if let Some(token) = self.token_items[start..self.token_index]
            .iter()
            .find(|t| t.token_kind == TokenKind::Static)
        {
            self.report_error(
                token.source_span,
                "syntax error: 'static' can only be used as a return type",
            );
        }
        ty
    }

    /// `?T`, `A|B`, `A&B`, `(A&B)|null`, including `static` (allowed in
    /// return types and class constant types).
    fn parse_any_type_decl(&mut self) -> TypeNode {
        if self.eat_kind(TokenKind::Question) {
            return TypeNode::Nullable(Box::new(self.parse_single_type()));
        }
        let first = self.parse_type_atom();
        if self.is_at_kind(TokenKind::Pipe) {
            let mut types = vec![first];
            while self.eat_kind(TokenKind::Pipe) {
                types.push(self.parse_type_atom());
            }
            return TypeNode::Union(types);
        }
        if self.is_at_intersection_amp() {
            let mut types = vec![first];
            while self.is_at_intersection_amp() {
                self.bump_token();
                types.push(self.parse_single_type());
            }
            return TypeNode::Intersection(types);
        }
        first
    }

    /// In `A&B $x` the `&` joins types; in `A &$x` or `A &...$x` it marks a
    /// by-reference parameter.
    fn is_at_intersection_amp(&self) -> bool {
        self.is_at_kind(TokenKind::Amp)
            && !matches!(
                self.peek_kind_at(1),
                TokenKind::Variable | TokenKind::Ellipsis
            )
    }

    fn parse_type_atom(&mut self) -> TypeNode {
        if self.eat_kind(TokenKind::LParen) {
            let mut types = vec![self.parse_single_type()];
            while self.eat_kind(TokenKind::Amp) {
                types.push(self.parse_single_type());
            }
            self.expect_kind(TokenKind::RParen, "')'");
            return TypeNode::Intersection(types);
        }
        self.parse_single_type()
    }

    fn parse_single_type(&mut self) -> TypeNode {
        if matches!(
            self.peek_kind(),
            TokenKind::Array | TokenKind::Callable | TokenKind::Static
        ) {
            let token = self.bump_token();
            return TypeNode::Named(NameNode {
                name_kind: NameKind::Unqualified,
                name_text: ByteString::from(self.get_token_text(token)),
                source_span: token.source_span,
            });
        }
        TypeNode::Named(self.parse_name("a type"))
    }

    fn parse_optional_return_type(&mut self) -> Option<TypeNode> {
        self.eat_kind(TokenKind::Colon)
            .then(|| self.parse_any_type_decl())
    }

    // ------------------------------------------------------------------
    // Attributes and parameters
    // ------------------------------------------------------------------

    /// Zero or more `#[...]` groups.
    fn parse_attribute_items(&mut self) -> Vec<AttributeNode> {
        let mut attrs = Vec::new();
        while self.eat_kind(TokenKind::AttributeStart) {
            loop {
                if self.is_at_kind(TokenKind::RBracket) {
                    break;
                }
                let start = self.get_start_offset();
                let name = self.parse_name("an attribute name");
                let args = if self.is_at_kind(TokenKind::LParen) {
                    match self.parse_arg_item_list() {
                        crate::syntax_tree::ArgItemList::List(args) => args,
                        crate::syntax_tree::ArgItemList::FirstClassCallable => {
                            self.report_error(
                                self.make_span_from(start),
                                "attribute arguments cannot be '...'",
                            );
                            Vec::new()
                        }
                    }
                } else {
                    Vec::new()
                };
                attrs.push(AttributeNode {
                    attribute_name: name,
                    arg_items: args,
                    source_span: self.make_span_from(start),
                });
                if !self.eat_kind(TokenKind::Comma) {
                    break;
                }
            }
            if !self.expect_kind(TokenKind::RBracket, "']' to close the attribute") {
                self.recover_to_statement_end();
            }
        }
        attrs
    }

    /// `(` params `)`
    fn parse_param_items(&mut self) -> Vec<ParamNode> {
        let mut params = Vec::new();
        if !self.expect_kind(TokenKind::LParen, "'(' to start the parameter list") {
            return params;
        }
        while !self.is_at_kind(TokenKind::RParen) && !self.is_at_kind(TokenKind::Eof) {
            let before = self.token_index;
            params.push(self.parse_param());
            if !self.eat_kind(TokenKind::Comma) {
                break;
            }
            if self.token_index == before {
                break;
            }
        }
        if !self.expect_kind(TokenKind::RParen, "')' to end the parameter list") {
            // Skip the rest of a broken parameter list.
            while !matches!(
                self.peek_kind(),
                TokenKind::RParen | TokenKind::LBrace | TokenKind::Eof
            ) {
                self.bump_token();
            }
            self.eat_kind(TokenKind::RParen);
        }
        params
    }

    fn parse_param(&mut self) -> ParamNode {
        let start = self.get_start_offset();
        let attributes = self.parse_attribute_items();
        let var_token = self.get_current_token();
        let modifiers = self.parse_modifier_set();
        // PHP's parser accepts any member modifier here and leaves invalid
        // ones (`static`, `abstract`) to the compiler, except `var`.
        if modifiers.is_var {
            self.report_error(
                var_token.source_span,
                "syntax error: unexpected 'var' in a parameter list",
            );
        }
        let ty = (!matches!(
            self.peek_kind(),
            TokenKind::Amp | TokenKind::Ellipsis | TokenKind::Variable
        ))
        .then(|| self.parse_type_decl());
        let by_ref = self.eat_kind(TokenKind::Amp);
        let variadic = self.eat_kind(TokenKind::Ellipsis);
        let name = self.parse_variable_ident("a parameter name like $value");
        let default = self.eat_kind(TokenKind::Eq).then(|| self.parse_expr());
        let hooks = if self.is_at_kind(TokenKind::LBrace) {
            self.parse_property_hook_items()
        } else {
            Vec::new()
        };
        ParamNode {
            attribute_items: attributes,
            modifier_set: modifiers,
            param_type: ty,
            by_ref,
            is_variadic: variadic,
            param_name: name,
            default_value: default,
            hook_items: hooks,
            source_span: self.make_span_from(start),
        }
    }

    /// `$name` as an identifier without the `$`.
    fn parse_variable_ident(&mut self, what: &str) -> IdentNode {
        if self.is_at_kind(TokenKind::Variable) {
            let token = self.bump_token();
            IdentNode {
                name_text: ByteString::from(&self.get_token_text(token)[1..]),
                source_span: token.source_span,
            }
        } else {
            self.report_expected(what);
            IdentNode {
                name_text: ByteString::default(),
                source_span: self.get_current_token().source_span,
            }
        }
    }

    /// Ends a statement: `;`, or `?>` which acts as one.
    fn expect_semicolon(&mut self) {
        if self.eat_kind(TokenKind::Semicolon) || self.eat_kind(TokenKind::CloseTag) {
            return;
        }
        if self.is_at_kind(TokenKind::Eof) {
            // PHP requires the `;`, but a missing one at end of file is a
            // clear, single error.
            self.report_expected("';'");
            return;
        }
        self.report_expected("';'");
        self.recover_to_statement_end();
    }
}

#[cfg(test)]
mod tests;
