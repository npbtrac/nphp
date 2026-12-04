//! A hand-written recursive-descent parser for PHP 8.5 and newer.
//!
//! - Statements and declarations: [`stmt_parser`] and [`class_parser`].
//! - Expressions use precedence climbing ("Pratt parsing"): [`expr_parser`].
//! - String interpolation (`"Hi $name"`, heredocs): [`string_parser`].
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
    /// PHP finds this one while compiling ("Multiple final modifiers are
    /// not allowed"): it is a fatal error, not a parse error.
    pub is_compile_error: bool,
    /// For a compile error: PHP prints its stack trace (`#0 {main}`), as it
    /// does for errors its compiler finds; not for the ones its parser
    /// finds.
    pub has_stack_trace: bool,
}

impl From<LexError> for ParseError {
    fn from(lex_error: LexError) -> Self {
        ParseError {
            source_span: lex_error.source_span,
            error_message: lex_error.error_message,
            is_compile_error: false,
            has_stack_trace: false,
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
pub fn parse_source(source_text: &[u8]) -> ParseResult {
    parse_source_with_version(source_text, PhpVersion::LATEST_VERSION)
}

/// Parses a file as a specific PHP version.
pub fn parse_source_with_version(source_text: &[u8], php_version: PhpVersion) -> ParseResult {
    let lex_result = lex_source_with_version(source_text, php_version);
    let mut file_parser = PhpParser::new(source_text, php_version, &lex_result.token_items);
    let stmt_items = file_parser.parse_top_level_items();
    let mut error_items: Vec<ParseError> = lex_result
        .error_items
        .into_iter()
        .map(ParseError::from)
        .collect();
    error_items.append(&mut file_parser.error_items);
    error_items.sort_by_key(|parse_error| parse_error.source_span.start_offset);
    // PHP's lexer checks the brackets as it reads them, before the parser
    // sees the token: its "Unmatched ')'" wins over a syntax error at the
    // same place or after it.
    if let Some(first_error) = error_items.first()
        && let Some(nesting_error) = find_nesting_error(source_text, &lex_result.token_items)
        && nesting_error.source_span.start_offset <= first_error.source_span.start_offset
    {
        error_items.insert(0, nesting_error);
    }
    ParseResult {
        source_file: SourceFile { stmt_items },
        error_items,
    }
}

/// The first bracket that doesn't match, as php-src's lexer reports it
/// (`report_bad_nesting()`): "Unmatched '}'", "Unclosed '{' on line 2
/// does not match ')'", or "Unclosed '{' on line 2" at the end of the file.
fn find_nesting_error(source_text: &[u8], token_items: &[PhpToken]) -> Option<ParseError> {
    let line_index = crate::LineIndex::new(source_text);
    let mut open_items: Vec<(char, u32)> = Vec::new();
    let make_error = |error_message: String, start_offset: u32| ParseError {
        source_span: SourceSpan {
            start_offset,
            end_offset: start_offset,
        },
        error_message,
        is_compile_error: false,
        has_stack_trace: false,
    };
    let describe_unclosed = |open_char: char, open_offset: u32, current_offset: u32| {
        let open_line = line_index.find_line_column(open_offset).0;
        if open_line == line_index.find_line_column(current_offset).0 {
            format!("Unclosed '{open_char}'")
        } else {
            format!("Unclosed '{open_char}' on line {open_line}")
        }
    };
    for token_item in token_items {
        let start_offset = token_item.source_span.start_offset;
        let (open_char, close_char) = match token_item.token_kind {
            TokenKind::LParen => (Some('('), None),
            TokenKind::LBracket | TokenKind::AttributeStart => (Some('['), None),
            TokenKind::LBrace => (Some('{'), None),
            TokenKind::RParen => (None, Some(')')),
            TokenKind::RBracket => (None, Some(']')),
            TokenKind::RBrace => (None, Some('}')),
            TokenKind::Eof => {
                let (open_char, open_offset) = *open_items.last()?;
                return Some(make_error(
                    describe_unclosed(open_char, open_offset, start_offset),
                    start_offset,
                ));
            }
            _ => (None, None),
        };
        if let Some(open_char) = open_char {
            open_items.push((open_char, start_offset));
            continue;
        }
        let Some(close_char) = close_char else {
            continue;
        };
        let Some((open_char, open_offset)) = open_items.pop() else {
            return Some(make_error(
                format!("Unmatched '{close_char}'"),
                start_offset,
            ));
        };
        let expected_close = match open_char {
            '(' => ')',
            '[' => ']',
            _ => '}',
        };
        if expected_close != close_char {
            return Some(make_error(
                format!(
                    "{} does not match '{close_char}'",
                    describe_unclosed(open_char, open_offset, start_offset)
                ),
                start_offset,
            ));
        }
    }
    None
}

pub(crate) struct PhpParser<'a> {
    source_code: &'a [u8],
    php_version: PhpVersion,
    /// Tokens without whitespace, comments or `<?php`. Always ends in `Eof`.
    token_items: Vec<PhpToken>,
    /// The doc comment (`/** ... */`) directly before each token, if any.
    doc_comment_items: Vec<Option<SourceSpan>>,
    token_index: usize,
    /// End of the previous token, for computing node spans.
    prev_end: u32,
    error_items: Vec<ParseError>,
    /// Current nesting of statements and expressions; see [`MAX_NESTING_DEPTH`].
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
    is_tab_indent: bool,
    /// For each function body being read: whether it uses `yield` (php-src
    /// marks generators while parsing too).
    generator_flag_items: Vec<bool>,
}

/// The deepest nesting the parser accepts, chosen to match PHP: its parser
/// has a 10,000-entry stack, so it accepts 9,993 nested `[` or `(` and
/// rejects 9,994 ("memory exhausted"). nphp counts depth slightly
/// differently, so for chains of unary operators it is one level stricter.
/// The parser's own stack grows on demand (see [`grow_stack`]), so reaching
/// this limit is an error, never a crash.
pub(crate) const MAX_NESTING_DEPTH: u32 = 9996;

/// Runs `stack_callback`, first moving to a fresh heap-allocated stack segment if less
/// than 128 KiB of stack is left. Deeply nested input recurses deeply.
pub(crate) fn grow_stack<R>(stack_callback: impl FnOnce() -> R) -> R {
    stacker::maybe_grow(128 * 1024, 4 * 1024 * 1024, stack_callback)
}

impl<'a> PhpParser<'a> {
    /// Starts reading a function body (see `generator_flag_items`).
    pub(super) fn begin_function_body(&mut self) {
        self.generator_flag_items.push(false);
    }

    /// `yield` makes the function being read a generator.
    pub(super) fn mark_generator(&mut self) {
        if let Some(generator_flag) = self.generator_flag_items.last_mut() {
            *generator_flag = true;
        }
    }

    /// Ends reading a function body: whether it used `yield`.
    pub(super) fn end_function_body(&mut self) -> bool {
        self.generator_flag_items.pop().unwrap_or(false)
    }

    fn new(source_text: &'a [u8], php_version: PhpVersion, all_token_items: &[PhpToken]) -> Self {
        let mut token_items = Vec::with_capacity(all_token_items.len() / 2);
        let mut doc_comment_items = Vec::with_capacity(all_token_items.len() / 2);
        let mut pending_doc = None;
        for &lexed_token in all_token_items {
            match lexed_token.token_kind {
                TokenKind::DocComment => pending_doc = Some(lexed_token.source_span),
                TokenKind::Whitespace | TokenKind::LineComment | TokenKind::BlockComment => {}
                TokenKind::OpenTag => {}
                _ => {
                    token_items.push(lexed_token);
                    doc_comment_items.push(pending_doc.take());
                }
            }
        }
        Self::create_from_token_items(source_text, php_version, token_items, doc_comment_items)
    }

    /// A parser over an already-filtered token list ending in `Eof`. Used
    /// for code embedded in strings.
    fn create_from_token_items(
        source_code: &'a [u8],
        php_version: PhpVersion,
        token_items: Vec<PhpToken>,
        doc_comment_items: Vec<Option<SourceSpan>>,
    ) -> Self {
        debug_assert_eq!(
            token_items.last().map(|last_token| last_token.token_kind),
            Some(TokenKind::Eof)
        );
        let prev_end = token_items
            .first()
            .map_or(0, |first_token| first_token.source_span.start_offset);
        PhpParser {
            source_code,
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
            is_tab_indent: false,
            generator_flag_items: Vec::new(),
        }
    }

    /// Enters one nesting level. Returns `false` (after reporting an error
    /// and skipping the rest of the input) when the input is nested too
    /// deeply. Each successful call must be paired with [`Self::leave_nesting`].
    fn enter_nesting(&mut self) -> bool {
        if self.nesting_depth >= MAX_NESTING_DEPTH {
            let error_span = self.get_current_token().source_span;
            self.report_error(
                error_span,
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

    fn peek_kind_at(&self, token_offset: usize) -> TokenKind {
        self.token_items
            .get(self.token_index + token_offset)
            .map_or(TokenKind::Eof, |peeked_token| peeked_token.token_kind)
    }

    fn is_at_kind(&self, expected_kind: TokenKind) -> bool {
        self.peek_kind() == expected_kind
    }

    fn bump_token(&mut self) -> PhpToken {
        let current_token = self.token_items[self.token_index];
        if current_token.token_kind != TokenKind::Eof {
            self.token_index += 1;
            self.prev_end = current_token.source_span.end_offset;
        }
        current_token
    }

    fn eat_kind(&mut self, expected_kind: TokenKind) -> bool {
        if self.is_at_kind(expected_kind) {
            self.bump_token();
            true
        } else {
            false
        }
    }

    /// Consumes `expected_kind` or reports an error (without consuming anything).
    fn expect_kind(&mut self, expected_kind: TokenKind, expected_text: &str) -> bool {
        if self.eat_kind(expected_kind) {
            true
        } else {
            self.report_expected(expected_text);
            false
        }
    }

    fn get_token_text(&self, source_token: PhpToken) -> &'a [u8] {
        &self.source_code[source_token.source_span.get_byte_range()]
    }

    /// Start offset of the current token.
    fn get_start_offset(&self) -> u32 {
        self.get_current_token().source_span.start_offset
    }

    /// Span from `start_offset` to the end of the last consumed token.
    fn make_span_from(&self, start_offset: u32) -> SourceSpan {
        SourceSpan {
            start_offset,
            end_offset: self.prev_end.max(start_offset),
        }
    }

    fn find_doc_comment(&self) -> Option<ByteString> {
        self.doc_comment_items[self.token_index]
            .map(|doc_span| ByteString::from(&self.source_code[doc_span.get_byte_range()]))
    }

    // ------------------------------------------------------------------
    // Errors and recovery
    // ------------------------------------------------------------------

    /// An error PHP reports while compiling, as a fatal error.
    pub(super) fn report_compile_error(
        &mut self,
        error_span: SourceSpan,
        error_message: impl Into<String>,
    ) {
        self.report_error(error_span, error_message);
        if let Some(last_error) = self.error_items.last_mut()
            && last_error.source_span.start_offset == error_span.start_offset
        {
            last_error.is_compile_error = true;
        }
    }

    /// Like [`Self::report_compile_error`], for an error PHP's compiler
    /// (not its parser) finds: shown with a stack trace.
    pub(super) fn report_late_compile_error(
        &mut self,
        error_span: SourceSpan,
        error_message: impl Into<String>,
    ) {
        self.report_compile_error(error_span, error_message);
        if let Some(last_error) = self.error_items.last_mut()
            && last_error.source_span.start_offset == error_span.start_offset
        {
            last_error.has_stack_trace = true;
        }
    }

    fn report_error(&mut self, error_span: SourceSpan, error_message: impl Into<String>) {
        // Avoid piling up several errors at the same spot.
        if self.error_items.last().is_some_and(|last_error| {
            last_error.source_span.start_offset == error_span.start_offset
        }) {
            return;
        }
        self.error_items.push(ParseError {
            source_span: error_span,
            error_message: error_message.into(),
            is_compile_error: false,
            has_stack_trace: false,
        });
    }

    fn report_expected(&mut self, expected_text: &str) {
        let current_token = self.get_current_token();
        let found_text = self.describe_token(current_token);
        self.report_error(
            current_token.source_span,
            format!("syntax error: expected {expected_text}, found {found_text}"),
        );
    }

    fn describe_token(&self, source_token: PhpToken) -> String {
        match source_token.token_kind {
            TokenKind::Eof => "end of file".into(),
            TokenKind::InlineHtml => "inline HTML".into(),
            _ => {
                let token_text = String::from_utf8_lossy(self.get_token_text(source_token));
                let short_text: String = token_text.chars().take(30).collect();
                if short_text.len() < token_text.len() {
                    format!("'{short_text}...'")
                } else {
                    format!("'{short_text}'")
                }
            }
        }
    }

    /// Skips to just after the next `;` (or before `}` / end of file) at the
    /// current nesting level. Always consumes at least one token unless at a
    /// boundary, so the caller is guaranteed to make progress.
    fn recover_to_statement_end(&mut self) {
        let mut bracket_depth = 0usize;
        loop {
            match self.peek_kind() {
                TokenKind::Eof => return,
                TokenKind::Semicolon | TokenKind::CloseTag if bracket_depth == 0 => {
                    self.bump_token();
                    return;
                }
                TokenKind::RBrace if bracket_depth == 0 => return,
                TokenKind::LBrace | TokenKind::LParen | TokenKind::LBracket => bracket_depth += 1,
                TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket => {
                    bracket_depth = bracket_depth.saturating_sub(1)
                }
                _ => {}
            }
            self.bump_token();
        }
    }

    // ------------------------------------------------------------------
    // Names
    // ------------------------------------------------------------------

    fn make_ident_from(&self, source_token: PhpToken) -> IdentNode {
        IdentNode {
            name_text: ByteString::from(self.get_token_text(source_token)),
            source_span: source_token.source_span,
        }
    }

    /// A plain identifier such as a function or class name.
    fn parse_ident(&mut self, expected_text: &str) -> IdentNode {
        if self.is_at_kind(TokenKind::Identifier) {
            let ident_token = self.bump_token();
            self.make_ident_from(ident_token)
        } else {
            self.report_expected(expected_text);
            IdentNode {
                name_text: ByteString::default(),
                source_span: self.get_current_token().source_span,
            }
        }
    }

    /// An identifier or a reserved word: method, constant, enum case and
    /// named-argument names may be keywords (`Foo::list()`, `case Default`).
    fn parse_ident_or_keyword(&mut self, expected_text: &str) -> IdentNode {
        if self.is_at_kind(TokenKind::Identifier) || self.peek_kind().is_keyword() {
            let ident_token = self.bump_token();
            self.make_ident_from(ident_token)
        } else {
            self.report_expected(expected_text);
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

    fn make_name_from(&self, source_token: PhpToken) -> NameNode {
        let name_kind = match source_token.token_kind {
            TokenKind::QualifiedName => NameKind::Qualified,
            TokenKind::FullyQualifiedName => NameKind::FullyQualified,
            TokenKind::RelativeName => NameKind::Relative,
            _ => NameKind::Unqualified,
        };
        NameNode {
            name_kind,
            name_text: ByteString::from(self.get_token_text(source_token)),
            source_span: source_token.source_span,
        }
    }

    /// A class, function or constant name.
    fn parse_name(&mut self, expected_text: &str) -> NameNode {
        if self.is_at_name() {
            let name_token = self.bump_token();
            self.make_name_from(name_token)
        } else {
            self.report_expected(expected_text);
            NameNode {
                name_kind: NameKind::Unqualified,
                name_text: ByteString::default(),
                source_span: self.get_current_token().source_span,
            }
        }
    }

    fn parse_name_items(&mut self, expected_text: &str) -> Vec<NameNode> {
        let mut name_items = vec![self.parse_name(expected_text)];
        while self.eat_kind(TokenKind::Comma) {
            name_items.push(self.parse_name(expected_text));
        }
        name_items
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
        let start_index = self.token_index;
        let type_node = self.parse_any_type_decl();
        if let Some(static_token) = self.token_items[start_index..self.token_index]
            .iter()
            .find(|type_token| type_token.token_kind == TokenKind::Static)
        {
            self.report_error(
                static_token.source_span,
                "syntax error: 'static' can only be used as a return type",
            );
        }
        type_node
    }

    /// `?T`, `A|B`, `A&B`, `(A&B)|null`, including `static` (allowed in
    /// return types and class constant types).
    fn parse_any_type_decl(&mut self) -> TypeNode {
        if self.eat_kind(TokenKind::Question) {
            return TypeNode::Nullable(Box::new(self.parse_single_type()));
        }
        let first_type = self.parse_type_atom();
        if self.is_at_kind(TokenKind::Pipe) {
            let mut type_items = vec![first_type];
            while self.eat_kind(TokenKind::Pipe) {
                type_items.push(self.parse_type_atom());
            }
            return TypeNode::Union(type_items);
        }
        if self.is_at_intersection_amp() {
            let mut type_items = vec![first_type];
            while self.is_at_intersection_amp() {
                self.bump_token();
                type_items.push(self.parse_single_type());
            }
            return TypeNode::Intersection(type_items);
        }
        first_type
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
            let mut type_items = vec![self.parse_single_type()];
            while self.eat_kind(TokenKind::Amp) {
                type_items.push(self.parse_single_type());
            }
            self.expect_kind(TokenKind::RParen, "')'");
            return TypeNode::Intersection(type_items);
        }
        self.parse_single_type()
    }

    fn parse_single_type(&mut self) -> TypeNode {
        if matches!(
            self.peek_kind(),
            TokenKind::Array | TokenKind::Callable | TokenKind::Static
        ) {
            let type_token = self.bump_token();
            return TypeNode::Named(NameNode {
                name_kind: NameKind::Unqualified,
                name_text: ByteString::from(self.get_token_text(type_token)),
                source_span: type_token.source_span,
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
        let mut attribute_items = Vec::new();
        while self.eat_kind(TokenKind::AttributeStart) {
            loop {
                if self.is_at_kind(TokenKind::RBracket) {
                    break;
                }
                let start_offset = self.get_start_offset();
                let attribute_name = self.parse_name("an attribute name");
                let arg_items = if self.is_at_kind(TokenKind::LParen) {
                    match self.parse_arg_item_list() {
                        crate::syntax_tree::ArgItemList::List(parsed_arg_items) => parsed_arg_items,
                        crate::syntax_tree::ArgItemList::FirstClassCallable => {
                            self.report_error(
                                self.make_span_from(start_offset),
                                "attribute arguments cannot be '...'",
                            );
                            Vec::new()
                        }
                    }
                } else {
                    Vec::new()
                };
                attribute_items.push(AttributeNode {
                    attribute_name,
                    arg_items,
                    source_span: self.make_span_from(start_offset),
                });
                if !self.eat_kind(TokenKind::Comma) {
                    break;
                }
            }
            if !self.expect_kind(TokenKind::RBracket, "']' to close the attribute") {
                self.recover_to_statement_end();
            }
        }
        attribute_items
    }

    /// `(` params `)`
    fn parse_param_items(&mut self) -> Vec<ParamNode> {
        let mut param_items = Vec::new();
        if !self.expect_kind(TokenKind::LParen, "'(' to start the parameter list") {
            return param_items;
        }
        while !self.is_at_kind(TokenKind::RParen) && !self.is_at_kind(TokenKind::Eof) {
            let before_index = self.token_index;
            param_items.push(self.parse_param());
            if !self.eat_kind(TokenKind::Comma) {
                break;
            }
            if self.token_index == before_index {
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
        param_items
    }

    fn parse_param(&mut self) -> ParamNode {
        let start_offset = self.get_start_offset();
        let attribute_items = self.parse_attribute_items();
        let var_token = self.get_current_token();
        let modifier_set = self.parse_modifier_set();
        // PHP's parser accepts any member modifier here and leaves invalid
        // ones (`static`, `abstract`) to the compiler, except `var`.
        if modifier_set.is_var {
            self.report_error(
                var_token.source_span,
                "syntax error: unexpected 'var' in a parameter list",
            );
        }
        let param_type = (!matches!(
            self.peek_kind(),
            TokenKind::Amp | TokenKind::Ellipsis | TokenKind::Variable
        ))
        .then(|| self.parse_type_decl());
        let by_ref = self.eat_kind(TokenKind::Amp);
        let is_variadic = self.eat_kind(TokenKind::Ellipsis);
        let param_name = self.parse_variable_ident("a parameter name like $value");
        let default_value = self.eat_kind(TokenKind::Eq).then(|| self.parse_expr());
        let hook_items = if self.is_at_kind(TokenKind::LBrace) {
            self.parse_property_hook_items()
        } else {
            Vec::new()
        };
        ParamNode {
            attribute_items,
            modifier_set,
            param_type,
            by_ref,
            is_variadic,
            param_name,
            default_value,
            hook_items,
            source_span: self.make_span_from(start_offset),
        }
    }

    /// `$name` as an identifier without the `$`.
    fn parse_variable_ident(&mut self, expected_text: &str) -> IdentNode {
        if self.is_at_kind(TokenKind::Variable) {
            let variable_token = self.bump_token();
            IdentNode {
                name_text: ByteString::from(&self.get_token_text(variable_token)[1..]),
                source_span: variable_token.source_span,
            }
        } else {
            self.report_expected(expected_text);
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
