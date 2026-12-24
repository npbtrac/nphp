//! Splits a PHP file into all of PHP 8.5's tokens, for `nphp check`
//! ([`crate::site_check`]), which reads whole sites and runs none of
//! their code. nphp's own front end (`source_lexer.rs`) knows only what
//! nphp runs, and stops at the first thing it refuses.
//!
//! It follows PHP's scanner (`Zend/zend_language_scanner.l`), state by
//! state: the tokens are those `token_get_all()` gives, bytes included.
//! `crates/nphp/tests/site_token_test.rs` compares the two on php-src's
//! own tests and on both reference sites. Short tags (`<?`) open PHP, as
//! they do with `php -n`.
//!
//! No input makes it panic, and each byte is looked at a few times at
//! most.

/// Declares [`TokenKind`], and the name PHP has for each kind.
macro_rules! declare_token_kinds {
    ($($kind_name:ident = $php_name:literal,)*) => {
        /// What a token is, by PHP's names for them.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum TokenKind {
            /// One character of its own (`;`, `{`, or `"` with a `b`
            /// before it).
            OwnCharacter(u8),
            $($kind_name,)*
        }

        impl TokenKind {
            /// PHP's name (`T_STRING`), as `token_name()` gives it; none
            /// for a character.
            #[allow(dead_code)]
            pub fn find_php_name(self) -> Option<&'static str> {
                match self {
                    TokenKind::OwnCharacter(_) => None,
                    $(TokenKind::$kind_name => Some($php_name),)*
                }
            }
        }
    };
}

declare_token_kinds! {
    AbstractWord = "T_ABSTRACT",
    AmpersandBeforeVariable = "T_AMPERSAND_FOLLOWED_BY_VAR_OR_VARARG",
    AmpersandAlone = "T_AMPERSAND_NOT_FOLLOWED_BY_VAR_OR_VARARG",
    AndEqual = "T_AND_EQUAL",
    ArrayWord = "T_ARRAY",
    ArrayCast = "T_ARRAY_CAST",
    AsWord = "T_AS",
    AttributeOpen = "T_ATTRIBUTE",
    BadCharacter = "T_BAD_CHARACTER",
    BooleanAnd = "T_BOOLEAN_AND",
    BooleanOr = "T_BOOLEAN_OR",
    BoolCast = "T_BOOL_CAST",
    BreakWord = "T_BREAK",
    CallableWord = "T_CALLABLE",
    CaseWord = "T_CASE",
    CatchWord = "T_CATCH",
    ClassWord = "T_CLASS",
    ClassConstant = "T_CLASS_C",
    CloneWord = "T_CLONE",
    CloseTag = "T_CLOSE_TAG",
    CoalesceMark = "T_COALESCE",
    CoalesceEqual = "T_COALESCE_EQUAL",
    CommentText = "T_COMMENT",
    ConcatEqual = "T_CONCAT_EQUAL",
    ConstWord = "T_CONST",
    ConstantString = "T_CONSTANT_ENCAPSED_STRING",
    ContinueWord = "T_CONTINUE",
    CurlyOpen = "T_CURLY_OPEN",
    DecreaseMark = "T_DEC",
    DeclareWord = "T_DECLARE",
    DefaultWord = "T_DEFAULT",
    DirectoryConstant = "T_DIR",
    DivideEqual = "T_DIV_EQUAL",
    FloatNumber = "T_DNUMBER",
    DoWord = "T_DO",
    DocComment = "T_DOC_COMMENT",
    DollarCurlyOpen = "T_DOLLAR_OPEN_CURLY_BRACES",
    DoubleArrow = "T_DOUBLE_ARROW",
    DoubleCast = "T_DOUBLE_CAST",
    DoubleColon = "T_DOUBLE_COLON",
    EchoWord = "T_ECHO",
    EllipsisMark = "T_ELLIPSIS",
    ElseWord = "T_ELSE",
    ElseifWord = "T_ELSEIF",
    EmptyWord = "T_EMPTY",
    StringPart = "T_ENCAPSED_AND_WHITESPACE",
    EnddeclareWord = "T_ENDDECLARE",
    EndforWord = "T_ENDFOR",
    EndforeachWord = "T_ENDFOREACH",
    EndifWord = "T_ENDIF",
    EndswitchWord = "T_ENDSWITCH",
    EndwhileWord = "T_ENDWHILE",
    HeredocEnd = "T_END_HEREDOC",
    EnumWord = "T_ENUM",
    EvalWord = "T_EVAL",
    ExitWord = "T_EXIT",
    ExtendsWord = "T_EXTENDS",
    FileConstant = "T_FILE",
    FinalWord = "T_FINAL",
    FinallyWord = "T_FINALLY",
    FnWord = "T_FN",
    ForWord = "T_FOR",
    ForeachWord = "T_FOREACH",
    FunctionWord = "T_FUNCTION",
    FunctionConstant = "T_FUNC_C",
    GlobalWord = "T_GLOBAL",
    GotoWord = "T_GOTO",
    HaltCompiler = "T_HALT_COMPILER",
    IfWord = "T_IF",
    ImplementsWord = "T_IMPLEMENTS",
    IncreaseMark = "T_INC",
    IncludeWord = "T_INCLUDE",
    IncludeOnceWord = "T_INCLUDE_ONCE",
    InlineHtml = "T_INLINE_HTML",
    InstanceofWord = "T_INSTANCEOF",
    InsteadofWord = "T_INSTEADOF",
    InterfaceWord = "T_INTERFACE",
    IntCast = "T_INT_CAST",
    IssetWord = "T_ISSET",
    EqualMark = "T_IS_EQUAL",
    GreaterOrEqual = "T_IS_GREATER_OR_EQUAL",
    IdenticalMark = "T_IS_IDENTICAL",
    NotEqual = "T_IS_NOT_EQUAL",
    NotIdentical = "T_IS_NOT_IDENTICAL",
    SmallerOrEqual = "T_IS_SMALLER_OR_EQUAL",
    LineConstant = "T_LINE",
    ListWord = "T_LIST",
    WholeNumber = "T_LNUMBER",
    LogicalAnd = "T_LOGICAL_AND",
    LogicalOr = "T_LOGICAL_OR",
    LogicalXor = "T_LOGICAL_XOR",
    MatchWord = "T_MATCH",
    MethodConstant = "T_METHOD_C",
    MinusEqual = "T_MINUS_EQUAL",
    ModuloEqual = "T_MOD_EQUAL",
    MultiplyEqual = "T_MUL_EQUAL",
    NamespaceWord = "T_NAMESPACE",
    FullName = "T_NAME_FULLY_QUALIFIED",
    QualifiedName = "T_NAME_QUALIFIED",
    RelativeName = "T_NAME_RELATIVE",
    NewWord = "T_NEW",
    NamespaceConstant = "T_NS_C",
    NamespaceSeparator = "T_NS_SEPARATOR",
    NullsafeArrow = "T_NULLSAFE_OBJECT_OPERATOR",
    OffsetNumber = "T_NUM_STRING",
    ObjectCast = "T_OBJECT_CAST",
    ObjectArrow = "T_OBJECT_OPERATOR",
    OpenTag = "T_OPEN_TAG",
    OpenTagWithEcho = "T_OPEN_TAG_WITH_ECHO",
    OrEqual = "T_OR_EQUAL",
    PipeMark = "T_PIPE",
    PlusEqual = "T_PLUS_EQUAL",
    PowerMark = "T_POW",
    PowerEqual = "T_POW_EQUAL",
    PrintWord = "T_PRINT",
    PrivateWord = "T_PRIVATE",
    PrivateSet = "T_PRIVATE_SET",
    PropertyConstant = "T_PROPERTY_C",
    ProtectedWord = "T_PROTECTED",
    ProtectedSet = "T_PROTECTED_SET",
    PublicWord = "T_PUBLIC",
    PublicSet = "T_PUBLIC_SET",
    ReadonlyWord = "T_READONLY",
    RequireWord = "T_REQUIRE",
    RequireOnceWord = "T_REQUIRE_ONCE",
    ReturnWord = "T_RETURN",
    ShiftLeft = "T_SL",
    ShiftLeftEqual = "T_SL_EQUAL",
    SpaceshipMark = "T_SPACESHIP",
    ShiftRight = "T_SR",
    ShiftRightEqual = "T_SR_EQUAL",
    HeredocStart = "T_START_HEREDOC",
    StaticWord = "T_STATIC",
    PlainName = "T_STRING",
    StringCast = "T_STRING_CAST",
    VariableNameInString = "T_STRING_VARNAME",
    SwitchWord = "T_SWITCH",
    ThrowWord = "T_THROW",
    TraitWord = "T_TRAIT",
    TraitConstant = "T_TRAIT_C",
    TryWord = "T_TRY",
    UnsetWord = "T_UNSET",
    UnsetCast = "T_UNSET_CAST",
    UseWord = "T_USE",
    VarWord = "T_VAR",
    VariableName = "T_VARIABLE",
    VoidCast = "T_VOID_CAST",
    WhileWord = "T_WHILE",
    WhiteSpace = "T_WHITESPACE",
    XorEqual = "T_XOR_EQUAL",
    YieldWord = "T_YIELD",
    YieldFrom = "T_YIELD_FROM",
}

/// A token: what it is, and its bytes, from `start_offset` to
/// `end_offset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiteToken {
    pub token_kind: TokenKind,
    pub start_offset: usize,
    pub end_offset: usize,
}

/// Splits a file, one token at a time.
pub struct SiteScanner<'code> {
    code_bytes: &'code [u8],
    byte_offset: usize,
    scan_state: ScanState,
    /// The states to go back to (at a `}`, after a property's name).
    state_items: Vec<ScanState>,
    /// The heredocs and nowdocs that are open.
    heredoc_items: Vec<OpenHeredoc>,
    /// What PHP's parser finds wrong in a token `token_get_all()` still
    /// gives.
    token_fault: Option<&'static str>,
}

impl<'code> SiteScanner<'code> {
    pub fn create_scanner(code_bytes: &'code [u8]) -> SiteScanner<'code> {
        SiteScanner {
            code_bytes,
            byte_offset: 0,
            scan_state: ScanState::OutsideTags,
            state_items: Vec::new(),
            heredoc_items: Vec::new(),
            token_fault: None,
        }
    }

    /// Leaves out a first line that starts with `#!`, as PHP does with a
    /// file it runs.
    pub fn skip_shebang_line(&mut self) {
        if self.code_bytes.starts_with(b"#!") {
            self.byte_offset = self
                .code_bytes
                .iter()
                .position(|&code_byte| code_byte == b'\n')
                .map_or(self.code_bytes.len(), |line_end| line_end + 1);
        }
    }

    /// What PHP's parser finds wrong in the last token, taken once.
    pub fn take_token_fault(&mut self) -> Option<&'static str> {
        self.token_fault.take()
    }

    /// The next token; `None` at the end.
    pub fn scan_token(&mut self) -> Option<SiteToken> {
        loop {
            let start_offset = self.byte_offset;
            if self.scan_state != ScanState::HeredocEnd && start_offset >= self.code_bytes.len() {
                return None;
            }
            let token_kind = match self.scan_state {
                ScanState::OutsideTags => Some(self.scan_outside_tags()),
                ScanState::InScript => Some(self.scan_script_token()),
                ScanState::PropertyName => self.scan_property_token(),
                ScanState::VariableName => self.scan_string_variable_name(),
                ScanState::VariableOffset => Some(self.scan_offset_token()),
                ScanState::DoubleQuotes => Some(self.scan_quoted_token(b'"')),
                ScanState::BackQuotes => Some(self.scan_quoted_token(b'`')),
                ScanState::HeredocText => Some(self.scan_heredoc_token()),
                ScanState::NowdocText => Some(self.scan_heredoc_text(false)),
                ScanState::HeredocEnd => Some(self.scan_heredoc_end()),
            };
            if let Some(token_kind) = token_kind {
                return Some(SiteToken {
                    token_kind,
                    start_offset,
                    end_offset: self.byte_offset,
                });
            }
        }
    }

    /// The byte `distance` after the current one; 0 past the end, as in
    /// PHP's buffer.
    fn peek_byte(&self, distance: usize) -> u8 {
        self.read_byte_at(self.byte_offset + distance)
    }

    fn read_byte_at(&self, byte_offset: usize) -> u8 {
        self.code_bytes.get(byte_offset).copied().unwrap_or(0)
    }

    fn take_bytes(&mut self, byte_count: usize, token_kind: TokenKind) -> TokenKind {
        self.byte_offset = (self.byte_offset + byte_count).min(self.code_bytes.len());
        token_kind
    }

    fn take_character(&mut self) -> TokenKind {
        let own_byte = self.peek_byte(0);
        self.take_bytes(1, TokenKind::OwnCharacter(own_byte))
    }

    fn push_state(&mut self, scan_state: ScanState) {
        self.state_items.push(self.scan_state);
        self.scan_state = scan_state;
    }

    fn pop_state(&mut self) {
        if let Some(scan_state) = self.state_items.pop() {
            self.scan_state = scan_state;
        }
    }

    /// The end of a label (`[a-zA-Z_\x80-\xff][a-zA-Z0-9_\x80-\xff]*`)
    /// at `start_offset`, or `start_offset` when there is none.
    fn find_label_end(&self, start_offset: usize) -> usize {
        if !is_label_start(self.read_byte_at(start_offset)) {
            return start_offset;
        }
        let mut end_offset = start_offset + 1;
        while is_label_byte(self.read_byte_at(end_offset)) {
            end_offset += 1;
        }
        end_offset
    }

    /// The length of the newline at `byte_offset`: 0 to 2.
    fn find_newline_length(&self, byte_offset: usize) -> usize {
        match (
            self.read_byte_at(byte_offset),
            self.read_byte_at(byte_offset + 1),
        ) {
            (b'\r', b'\n') => 2,
            (b'\r' | b'\n', _) => 1,
            _ => 0,
        }
    }

    /// Text outside the tags, or an opening tag.
    fn scan_outside_tags(&mut self) -> TokenKind {
        let rest_bytes = &self.code_bytes[self.byte_offset..];
        if rest_bytes.starts_with(b"<?=") {
            self.scan_state = ScanState::InScript;
            return self.take_bytes(3, TokenKind::OpenTagWithEcho);
        }
        if rest_bytes.starts_with(b"<?") {
            self.scan_state = ScanState::InScript;
            let has_name = rest_bytes
                .get(2..5)
                .is_some_and(|name_bytes| name_bytes.eq_ignore_ascii_case(b"php"));
            if has_name {
                let after_offset = self.byte_offset + 5;
                let space_length = match self.read_byte_at(after_offset) {
                    b' ' | b'\t' => 1,
                    _ => self.find_newline_length(after_offset),
                };
                if space_length > 0 || after_offset == self.code_bytes.len() {
                    return self.take_bytes(5 + space_length, TokenKind::OpenTag);
                }
            }
            return self.take_bytes(2, TokenKind::OpenTag);
        }
        let text_length = rest_bytes[1..]
            .windows(2)
            .position(|byte_pair| byte_pair == b"<?")
            .map_or(rest_bytes.len(), |tag_offset| tag_offset + 1);
        self.take_bytes(text_length, TokenKind::InlineHtml)
    }

    /// A token of PHP's own text.
    fn scan_script_token(&mut self) -> TokenKind {
        let first_byte = self.peek_byte(0);
        let second_byte = self.peek_byte(1);
        match first_byte {
            b' ' | b'\n' | b'\r' | b'\t' => self.scan_white_space(),
            b'#' if second_byte == b'[' => self.take_bytes(2, TokenKind::AttributeOpen),
            b'#' => self.scan_line_comment(1),
            b'/' if second_byte == b'/' => self.scan_line_comment(2),
            b'/' if second_byte == b'*' => self.scan_block_comment(),
            b'$' if is_label_start(second_byte) => self.scan_variable(),
            b'b' | b'B' if matches!(second_byte, b'\'' | b'"') => self.scan_string_start(1),
            b'b' | b'B' if second_byte == b'<' => self
                .scan_heredoc_start(1)
                .unwrap_or_else(|| self.scan_name()),
            b'\'' | b'"' => self.scan_string_start(0),
            b'`' => {
                self.scan_state = ScanState::BackQuotes;
                self.take_character()
            }
            b'0'..=b'9' => self.scan_number(),
            b'.' if second_byte.is_ascii_digit() => self.scan_number(),
            b'\\' => {
                if is_label_start(second_byte) {
                    self.byte_offset = self.find_name_end(self.byte_offset + 1);
                    TokenKind::FullName
                } else {
                    self.take_bytes(1, TokenKind::NamespaceSeparator)
                }
            }
            b'{' => {
                self.push_state(ScanState::InScript);
                self.take_character()
            }
            b'}' => {
                self.pop_state();
                self.take_character()
            }
            b'(' => self.scan_cast().unwrap_or_else(|| self.take_character()),
            _ if is_label_start(first_byte) => self.scan_name(),
            _ => self.scan_mark(),
        }
    }

    fn scan_white_space(&mut self) -> TokenKind {
        while matches!(self.peek_byte(0), b' ' | b'\n' | b'\r' | b'\t') {
            self.byte_offset += 1;
        }
        TokenKind::WhiteSpace
    }

    /// `// ...` and `# ...`, up to the end of the line or `?>`.
    fn scan_line_comment(&mut self, mark_length: usize) -> TokenKind {
        self.byte_offset += mark_length;
        while self.byte_offset < self.code_bytes.len() {
            match self.peek_byte(0) {
                b'\r' | b'\n' => break,
                b'?' if self.peek_byte(1) == b'>' => break,
                _ => self.byte_offset += 1,
            }
        }
        TokenKind::CommentText
    }

    fn scan_block_comment(&mut self) -> TokenKind {
        let is_doc_comment =
            self.peek_byte(2) == b'*' && matches!(self.peek_byte(3), b' ' | b'\n' | b'\r' | b'\t');
        self.byte_offset += if is_doc_comment { 4 } else { 2 };
        let rest_bytes = &self.code_bytes[self.byte_offset..];
        match rest_bytes
            .windows(2)
            .position(|byte_pair| byte_pair == b"*/")
        {
            Some(end_offset) => self.byte_offset += end_offset + 2,
            None => {
                self.byte_offset = self.code_bytes.len();
                self.token_fault = Some("a comment is not closed");
            }
        }
        if is_doc_comment {
            TokenKind::DocComment
        } else {
            TokenKind::CommentText
        }
    }

    /// `$name`.
    fn scan_variable(&mut self) -> TokenKind {
        self.byte_offset = self.find_label_end(self.byte_offset + 1);
        TokenKind::VariableName
    }

    /// Where a name with its `\` parts ends (`Foo\Bar`), from a label.
    fn find_name_end(&self, start_offset: usize) -> usize {
        let mut end_offset = self.find_label_end(start_offset);
        while self.read_byte_at(end_offset) == b'\\'
            && is_label_start(self.read_byte_at(end_offset + 1))
        {
            end_offset = self.find_label_end(end_offset + 1);
        }
        end_offset
    }

    /// A keyword, or a name with its parts.
    fn scan_name(&mut self) -> TokenKind {
        let label_end = self.find_label_end(self.byte_offset);
        let name_end = self.find_name_end(self.byte_offset);
        let label_bytes = &self.code_bytes[self.byte_offset..label_end];
        if name_end > label_end {
            self.byte_offset = name_end;
            return if label_bytes.eq_ignore_ascii_case(b"namespace") {
                TokenKind::RelativeName
            } else {
                TokenKind::QualifiedName
            };
        }
        let mut token_kind = find_keyword_kind(label_bytes);
        let mut token_end = label_end;
        match token_kind {
            TokenKind::PublicWord | TokenKind::ProtectedWord | TokenKind::PrivateWord
                if self
                    .code_bytes
                    .get(label_end..label_end + 5)
                    .is_some_and(|set_bytes| set_bytes.eq_ignore_ascii_case(b"(set)")) =>
            {
                token_end += 5;
                token_kind = match token_kind {
                    TokenKind::PublicWord => TokenKind::PublicSet,
                    TokenKind::ProtectedWord => TokenKind::ProtectedSet,
                    _ => TokenKind::PrivateSet,
                };
            }
            TokenKind::YieldWord => {
                let from_offset = self.skip_blank_bytes(label_end);
                if from_offset > label_end
                    && self
                        .code_bytes
                        .get(from_offset..from_offset + 4)
                        .is_some_and(|from_bytes| from_bytes.eq_ignore_ascii_case(b"from"))
                    && !is_label_byte(self.read_byte_at(from_offset + 4))
                {
                    token_end = from_offset + 4;
                    token_kind = TokenKind::YieldFrom;
                }
            }
            // `enum` is a word of PHP's only before a name.
            TokenKind::EnumWord => {
                let next_offset = self.skip_blank_bytes(label_end);
                let next_bytes = &self.code_bytes[next_offset.min(self.code_bytes.len())..];
                let has_parent_word = [&b"extends"[..], b"implements"].iter().any(|parent_word| {
                    next_bytes
                        .get(..parent_word.len())
                        .is_some_and(|word_bytes| word_bytes.eq_ignore_ascii_case(parent_word))
                });
                if next_offset == label_end
                    || has_parent_word
                    || !is_label_start(self.read_byte_at(next_offset))
                {
                    token_kind = TokenKind::PlainName;
                }
            }
            _ => {}
        }
        self.byte_offset = token_end;
        token_kind
    }

    /// Past white space and comments, those that end; a line comment
    /// needs its newline.
    fn skip_blank_bytes(&self, start_offset: usize) -> usize {
        let mut byte_offset = start_offset;
        loop {
            let first_byte = self.read_byte_at(byte_offset);
            let second_byte = self.read_byte_at(byte_offset + 1);
            let blank_end = match first_byte {
                b' ' | b'\n' | b'\r' | b'\t' => Some(byte_offset + 1),
                b'#' if second_byte != b'[' => self.find_line_comment_end(byte_offset + 1),
                b'/' if second_byte == b'/' => self.find_line_comment_end(byte_offset + 2),
                b'/' if second_byte == b'*' => {
                    let comment_bytes = &self.code_bytes[byte_offset + 2..];
                    comment_bytes
                        .windows(2)
                        .position(|byte_pair| byte_pair == b"*/")
                        .filter(|&end_offset| !comment_bytes[..end_offset].contains(&0))
                        .map(|end_offset| byte_offset + 2 + end_offset + 2)
                }
                _ => None,
            };
            match blank_end {
                Some(blank_end) => byte_offset = blank_end,
                None => return byte_offset,
            }
        }
    }

    fn find_line_comment_end(&self, start_offset: usize) -> Option<usize> {
        let line_length = self.code_bytes[start_offset..]
            .iter()
            .position(|code_byte| matches!(code_byte, 0 | b'\n' | b'\r'))?;
        (self.code_bytes[start_offset + line_length] != 0).then_some(start_offset + line_length + 1)
    }

    /// `(int)` and the other casts.
    fn scan_cast(&mut self) -> Option<TokenKind> {
        let mut word_start = self.byte_offset + 1;
        while matches!(self.read_byte_at(word_start), b' ' | b'\t') {
            word_start += 1;
        }
        let word_end = self.find_label_end(word_start);
        let mut close_offset = word_end;
        while matches!(self.read_byte_at(close_offset), b' ' | b'\t') {
            close_offset += 1;
        }
        if word_end - word_start > 7 || self.read_byte_at(close_offset) != b')' {
            return None;
        }
        let cast_word = self.code_bytes[word_start..word_end].to_ascii_lowercase();
        let token_kind = match cast_word.as_slice() {
            b"int" | b"integer" => TokenKind::IntCast,
            b"float" | b"double" => TokenKind::DoubleCast,
            b"real" => {
                self.token_fault = Some("the (real) cast was taken out of PHP");
                TokenKind::DoubleCast
            }
            b"string" | b"binary" => TokenKind::StringCast,
            b"array" => TokenKind::ArrayCast,
            b"object" => TokenKind::ObjectCast,
            b"bool" | b"boolean" => TokenKind::BoolCast,
            b"unset" => TokenKind::UnsetCast,
            b"void" => TokenKind::VoidCast,
            _ => return None,
        };
        self.byte_offset = close_offset + 1;
        Some(token_kind)
    }

    /// Operators and the characters that are tokens themselves.
    fn scan_mark(&mut self) -> TokenKind {
        let mark_bytes = [self.peek_byte(0), self.peek_byte(1), self.peek_byte(2)];
        let (mark_length, token_kind) = match mark_bytes {
            [b'?', b'-', b'>'] => {
                self.push_state(ScanState::PropertyName);
                (3, TokenKind::NullsafeArrow)
            }
            [b'-', b'>', _] => {
                self.push_state(ScanState::PropertyName);
                (2, TokenKind::ObjectArrow)
            }
            [b'?', b'>', _] => {
                self.scan_state = ScanState::OutsideTags;
                let newline_length = self.find_newline_length(self.byte_offset + 2);
                (2 + newline_length, TokenKind::CloseTag)
            }
            [b'<', b'<', b'<'] => {
                if let Some(token_kind) = self.scan_heredoc_start(0) {
                    return token_kind;
                }
                (2, TokenKind::ShiftLeft)
            }
            [b'.', b'.', b'.'] => (3, TokenKind::EllipsisMark),
            [b'=', b'=', b'='] => (3, TokenKind::IdenticalMark),
            [b'!', b'=', b'='] => (3, TokenKind::NotIdentical),
            [b'<', b'=', b'>'] => (3, TokenKind::SpaceshipMark),
            [b'*', b'*', b'='] => (3, TokenKind::PowerEqual),
            [b'<', b'<', b'='] => (3, TokenKind::ShiftLeftEqual),
            [b'>', b'>', b'='] => (3, TokenKind::ShiftRightEqual),
            [b'?', b'?', b'='] => (3, TokenKind::CoalesceEqual),
            [b':', b':', _] => (2, TokenKind::DoubleColon),
            [b'?', b'?', _] => (2, TokenKind::CoalesceMark),
            [b'=', b'>', _] => (2, TokenKind::DoubleArrow),
            [b'+', b'+', _] => (2, TokenKind::IncreaseMark),
            [b'-', b'-', _] => (2, TokenKind::DecreaseMark),
            [b'=', b'=', _] => (2, TokenKind::EqualMark),
            [b'!', b'=', _] | [b'<', b'>', _] => (2, TokenKind::NotEqual),
            [b'<', b'=', _] => (2, TokenKind::SmallerOrEqual),
            [b'>', b'=', _] => (2, TokenKind::GreaterOrEqual),
            [b'+', b'=', _] => (2, TokenKind::PlusEqual),
            [b'-', b'=', _] => (2, TokenKind::MinusEqual),
            [b'*', b'=', _] => (2, TokenKind::MultiplyEqual),
            [b'*', b'*', _] => (2, TokenKind::PowerMark),
            [b'/', b'=', _] => (2, TokenKind::DivideEqual),
            [b'.', b'=', _] => (2, TokenKind::ConcatEqual),
            [b'%', b'=', _] => (2, TokenKind::ModuloEqual),
            [b'&', b'=', _] => (2, TokenKind::AndEqual),
            [b'|', b'=', _] => (2, TokenKind::OrEqual),
            [b'^', b'=', _] => (2, TokenKind::XorEqual),
            [b'|', b'>', _] => (2, TokenKind::PipeMark),
            [b'|', b'|', _] => (2, TokenKind::BooleanOr),
            [b'&', b'&', _] => (2, TokenKind::BooleanAnd),
            [b'<', b'<', _] => (2, TokenKind::ShiftLeft),
            [b'>', b'>', _] => (2, TokenKind::ShiftRight),
            [b'&', ..] => {
                let next_offset = self.skip_blank_bytes(self.byte_offset + 1);
                let is_before_variable = self.read_byte_at(next_offset) == b'$'
                    || self
                        .code_bytes
                        .get(next_offset..next_offset + 3)
                        .is_some_and(|next_bytes| next_bytes == b"...");
                if is_before_variable {
                    (1, TokenKind::AmpersandBeforeVariable)
                } else {
                    (1, TokenKind::AmpersandAlone)
                }
            }
            [own_byte, ..]
                if is_own_character(own_byte) || matches!(own_byte, b'[' | b']' | b')') =>
            {
                (1, TokenKind::OwnCharacter(own_byte))
            }
            _ => (1, TokenKind::BadCharacter),
        };
        self.take_bytes(mark_length, token_kind)
    }

    /// A whole number or a float, in any form.
    fn scan_number(&mut self) -> TokenKind {
        let number_start = self.byte_offset;
        if self.peek_byte(0) == b'0' {
            type DigitTest = fn(&u8) -> bool;
            let digit_test: Option<(DigitTest, usize, u8)> = match self.peek_byte(1) {
                b'x' | b'X' => Some((u8::is_ascii_hexdigit, 16, b'7')),
                b'b' | b'B' => Some((|digit_byte| matches!(digit_byte, b'0' | b'1'), 64, b'0')),
                // 21 octal digits are 63 bits.
                b'o' | b'O' => Some((|digit_byte| matches!(digit_byte, b'0'..=b'7'), 22, b'0')),
                _ => None,
            };
            if let Some((digit_test, digit_limit, first_limit)) = digit_test {
                let digit_end = self.find_digits_end(number_start + 2, digit_test);
                if digit_end > number_start + 2 {
                    self.byte_offset = digit_end;
                    let (digit_count, first_digit) = self.count_digits(number_start + 2, digit_end);
                    let fits_integer = digit_count < digit_limit
                        || (digit_count == digit_limit && first_digit <= first_limit);
                    return if fits_integer {
                        TokenKind::WholeNumber
                    } else {
                        TokenKind::FloatNumber
                    };
                }
            }
        }
        let whole_end = self.find_digits_end(number_start, u8::is_ascii_digit);
        let mut number_end = whole_end;
        if self.read_byte_at(whole_end) == b'.' {
            number_end = self.find_digits_end(whole_end + 1, u8::is_ascii_digit);
        }
        if matches!(self.read_byte_at(number_end), b'e' | b'E') {
            let sign_length = usize::from(matches!(self.read_byte_at(number_end + 1), b'+' | b'-'));
            let power_start = number_end + 1 + sign_length;
            let power_end = self.find_digits_end(power_start, u8::is_ascii_digit);
            if power_end > power_start {
                number_end = power_end;
            }
        }
        self.byte_offset = number_end;
        if number_end > whole_end || whole_end == number_start {
            return TokenKind::FloatNumber;
        }
        self.find_whole_kind(number_start, whole_end)
    }

    /// Whether a number written with digits alone fits 64 bits.
    fn find_whole_kind(&mut self, number_start: usize, number_end: usize) -> TokenKind {
        let is_octal = self.read_byte_at(number_start) == b'0';
        let number_base: u64 = if is_octal { 8 } else { 10 };
        let mut number_value = Some(0u64);
        for &digit_byte in &self.code_bytes[number_start..number_end] {
            if digit_byte == b'_' {
                continue;
            }
            if is_octal && digit_byte >= b'8' {
                self.token_fault = Some("a number is not valid");
                break;
            }
            number_value = number_value
                .and_then(|value_before| value_before.checked_mul(number_base))
                .and_then(|shifted_value| shifted_value.checked_add(u64::from(digit_byte - b'0')));
        }
        match number_value {
            Some(number_value) if i64::try_from(number_value).is_ok() => TokenKind::WholeNumber,
            _ => TokenKind::FloatNumber,
        }
    }

    /// The end of `[0-9]+(_[0-9]+)*` at `start_offset` (`start_offset`
    /// when there is no digit), with the digits `is_digit` takes.
    fn find_digits_end(&self, start_offset: usize, is_digit: fn(&u8) -> bool) -> usize {
        let mut end_offset = start_offset;
        loop {
            let digit_start = if end_offset > start_offset && self.read_byte_at(end_offset) == b'_'
            {
                end_offset + 1
            } else {
                end_offset
            };
            if !is_digit(&self.read_byte_at(digit_start)) {
                return end_offset;
            }
            end_offset = digit_start + 1;
        }
    }

    /// How many digits there are after the zeros at the start, and the
    /// first of them.
    fn count_digits(&self, start_offset: usize, end_offset: usize) -> (usize, u8) {
        let mut digit_items = self.code_bytes[start_offset..end_offset]
            .iter()
            .copied()
            .filter(|&digit_byte| digit_byte != b'_')
            .skip_while(|&digit_byte| digit_byte == b'0');
        match digit_items.next() {
            Some(first_digit) => (digit_items.count() + 1, first_digit),
            None => (0, b'0'),
        }
    }

    /// A string in `'` or `"`: whole when it has no variable, else its
    /// opening quote.
    fn scan_string_start(&mut self, prefix_length: usize) -> TokenKind {
        let quote_offset = self.byte_offset + prefix_length;
        let mut scan_offset = quote_offset + 1;
        if self.read_byte_at(quote_offset) == b'\'' {
            while scan_offset < self.code_bytes.len() {
                match self.code_bytes[scan_offset] {
                    b'\'' => {
                        self.byte_offset = scan_offset + 1;
                        return TokenKind::ConstantString;
                    }
                    b'\\' => scan_offset += 2,
                    _ => scan_offset += 1,
                }
            }
            self.byte_offset = self.code_bytes.len();
            return TokenKind::StringPart;
        }
        if let (scan_offset, true) = self.find_quoted_end(scan_offset, b'"') {
            self.check_unicode_escapes(quote_offset + 1, scan_offset);
            self.byte_offset = scan_offset + 1;
            return TokenKind::ConstantString;
        }
        self.scan_state = ScanState::DoubleQuotes;
        self.take_bytes(prefix_length + 1, TokenKind::OwnCharacter(b'"'))
    }

    /// Where text in `"` or backquotes ends from `scan_offset` on: at the
    /// quote (`true`), at a variable, or at the end of the file.
    fn find_quoted_end(&self, mut scan_offset: usize, quote_byte: u8) -> (usize, bool) {
        while scan_offset < self.code_bytes.len() {
            let code_byte = self.code_bytes[scan_offset];
            if code_byte == quote_byte {
                return (scan_offset, true);
            }
            if self.is_variable_start(scan_offset) {
                return (scan_offset, false);
            }
            scan_offset += if code_byte == b'\\' { 2 } else { 1 };
        }
        (self.code_bytes.len(), false)
    }

    /// Whether a variable or an expression in a string starts here
    /// (`$name`, `${`, `{$`).
    fn is_variable_start(&self, byte_offset: usize) -> bool {
        let next_byte = self.read_byte_at(byte_offset + 1);
        match self.code_bytes[byte_offset] {
            b'$' => is_label_start(next_byte) || next_byte == b'{',
            b'{' => next_byte == b'$',
            _ => false,
        }
    }

    /// `\u{...}` in a string must name a character.
    fn check_unicode_escapes(&mut self, start_offset: usize, end_offset: usize) {
        let string_bytes = &self.code_bytes[start_offset..end_offset.min(self.code_bytes.len())];
        let mut scan_offset = 0;
        while let Some(escape_distance) = string_bytes[scan_offset..]
            .iter()
            .position(|&string_byte| string_byte == b'\\')
        {
            let escape_bytes = &string_bytes[scan_offset + escape_distance + 1..];
            if escape_bytes.starts_with(b"u{") {
                let digit_bytes = escape_bytes[2..]
                    .split(|&string_byte| string_byte == b'}')
                    .next()
                    .unwrap_or_default();
                let is_closed = escape_bytes.len() > 2 + digit_bytes.len();
                let is_valid = is_closed
                    && !digit_bytes.is_empty()
                    && digit_bytes.iter().all(u8::is_ascii_hexdigit)
                    && digit_bytes
                        .iter()
                        .skip_while(|&&digit_byte| digit_byte == b'0')
                        .try_fold(0u32, |code_point, &digit_byte| {
                            let digit_value = char::from(digit_byte).to_digit(16)?;
                            Some(code_point * 16 + digit_value).filter(|&value| value <= 0x10_FFFF)
                        })
                        .is_some();
                if !is_valid {
                    self.token_fault = Some("a \\u{...} in a string is not valid");
                    return;
                }
            }
            scan_offset += escape_distance + 2;
            if scan_offset >= string_bytes.len() {
                return;
            }
        }
    }

    /// The start of a variable in a string, a heredoc or backquotes, if
    /// one is here.
    fn scan_string_variable(&mut self) -> Option<TokenKind> {
        match (self.peek_byte(0), self.peek_byte(1)) {
            (b'$', b'{') => {
                self.push_state(ScanState::VariableName);
                Some(self.take_bytes(2, TokenKind::DollarCurlyOpen))
            }
            (b'{', b'$') => {
                self.push_state(ScanState::InScript);
                Some(self.take_bytes(1, TokenKind::CurlyOpen))
            }
            (b'$', next_byte) if is_label_start(next_byte) => {
                let token_kind = self.scan_variable();
                let rest_bytes = &self.code_bytes[self.byte_offset..];
                let arrow_length = if rest_bytes.starts_with(b"->") {
                    2
                } else if rest_bytes.starts_with(b"?->") {
                    3
                } else {
                    0
                };
                if rest_bytes.starts_with(b"[") {
                    self.push_state(ScanState::VariableOffset);
                } else if arrow_length > 0 && is_label_start(self.peek_byte(arrow_length)) {
                    self.push_state(ScanState::PropertyName);
                }
                Some(token_kind)
            }
            _ => None,
        }
    }

    /// Inside `"..."` or backquotes.
    fn scan_quoted_token(&mut self, quote_byte: u8) -> TokenKind {
        if self.peek_byte(0) == quote_byte {
            self.scan_state = ScanState::InScript;
            return self.take_character();
        }
        if let Some(token_kind) = self.scan_string_variable() {
            return token_kind;
        }
        let start_offset = self.byte_offset;
        let (end_offset, _) = self.find_quoted_end(start_offset, quote_byte);
        self.check_unicode_escapes(start_offset, end_offset);
        self.byte_offset = end_offset;
        TokenKind::StringPart
    }

    /// After `->`: the property's name is a name, also when it is a
    /// keyword. `None` when the state is over with no token.
    fn scan_property_token(&mut self) -> Option<TokenKind> {
        let first_byte = self.peek_byte(0);
        let second_byte = self.peek_byte(1);
        match first_byte {
            b' ' | b'\n' | b'\r' | b'\t' => Some(self.scan_white_space()),
            b'-' if second_byte == b'>' => Some(self.take_bytes(2, TokenKind::ObjectArrow)),
            b'?' if second_byte == b'-' && self.peek_byte(2) == b'>' => {
                Some(self.take_bytes(3, TokenKind::NullsafeArrow))
            }
            b'#' => Some(self.scan_line_comment(1)),
            b'/' if second_byte == b'/' => Some(self.scan_line_comment(2)),
            b'/' if second_byte == b'*' => Some(self.scan_block_comment()),
            _ => {
                self.pop_state();
                if !is_label_start(first_byte) {
                    return None;
                }
                self.byte_offset = self.find_label_end(self.byte_offset);
                Some(TokenKind::PlainName)
            }
        }
    }

    /// After `${`: a variable's name before `[` or `}`, else an
    /// expression.
    fn scan_string_variable_name(&mut self) -> Option<TokenKind> {
        self.scan_state = ScanState::InScript;
        let label_end = self.find_label_end(self.byte_offset);
        if label_end > self.byte_offset && matches!(self.read_byte_at(label_end), b'[' | b'}') {
            self.byte_offset = label_end;
            return Some(TokenKind::VariableNameInString);
        }
        None
    }

    /// Between `[` and `]` of a variable in a string.
    fn scan_offset_token(&mut self) -> TokenKind {
        let first_byte = self.peek_byte(0);
        match first_byte {
            b']' => {
                self.pop_state();
                self.take_character()
            }
            b'0'..=b'9' => {
                let number_start = self.byte_offset;
                let is_digit: fn(&u8) -> bool = match self.peek_byte(1) {
                    b'x' | b'X' => u8::is_ascii_hexdigit,
                    b'b' | b'B' => |digit_byte| matches!(digit_byte, b'0' | b'1'),
                    b'o' | b'O' => |digit_byte| matches!(digit_byte, b'0'..=b'7'),
                    _ => |_| false,
                };
                self.byte_offset = self.find_digits_end(number_start, u8::is_ascii_digit);
                if first_byte == b'0' {
                    let prefixed_end = self.find_digits_end(number_start + 2, is_digit);
                    if prefixed_end > number_start + 2 {
                        self.byte_offset = prefixed_end;
                    }
                }
                TokenKind::OffsetNumber
            }
            b'$' if is_label_start(self.peek_byte(1)) => self.scan_variable(),
            b' ' | b'\n' | b'\r' | b'\t' | b'\\' | b'\'' | b'#' => {
                self.pop_state();
                TokenKind::StringPart
            }
            _ if is_label_start(first_byte) => {
                self.byte_offset = self.find_label_end(self.byte_offset);
                TokenKind::PlainName
            }
            b'[' | b'(' | b')' | b'{' | b'}' | b'"' | b'`' => self.take_character(),
            _ if is_own_character(first_byte) => self.take_character(),
            _ => self.take_bytes(1, TokenKind::BadCharacter),
        }
    }

    /// `<<<LABEL` and its newline, with a `b` before it or not; `None`
    /// when it is something else.
    fn scan_heredoc_start(&mut self, prefix_length: usize) -> Option<TokenKind> {
        let mark_offset = self.byte_offset + prefix_length;
        if !self.code_bytes[mark_offset..].starts_with(b"<<<") {
            return None;
        }
        let mut label_start = mark_offset + 3;
        while matches!(self.read_byte_at(label_start), b' ' | b'\t') {
            label_start += 1;
        }
        let quote_byte = self.read_byte_at(label_start);
        let has_quote = matches!(quote_byte, b'\'' | b'"');
        if has_quote {
            label_start += 1;
        }
        let label_end = self.find_label_end(label_start);
        if label_end == label_start || (has_quote && self.read_byte_at(label_end) != quote_byte) {
            return None;
        }
        let line_end = label_end + usize::from(has_quote);
        let newline_length = self.find_newline_length(line_end);
        if newline_length == 0 {
            return None;
        }
        self.byte_offset = line_end + newline_length;
        let mut open_heredoc = OpenHeredoc {
            label_start,
            label_length: label_end - label_start,
            close_indentation: 0,
            uses_spaces: false,
            least_indentation: usize::MAX,
            first_tab: usize::MAX,
            first_space: usize::MAX,
        };
        self.scan_state = if quote_byte == b'\'' {
            ScanState::NowdocText
        } else {
            ScanState::HeredocText
        };
        if let Some(close_indentation) = self.find_heredoc_close(self.byte_offset, &open_heredoc) {
            open_heredoc.close_indentation = close_indentation;
            self.scan_state = ScanState::HeredocEnd;
        } else if self.byte_offset < self.code_bytes.len()
            && self.is_variable_start(self.byte_offset)
            && quote_byte != b'\''
        {
            open_heredoc.least_indentation = 0;
        }
        self.heredoc_items.push(open_heredoc);
        Some(TokenKind::HeredocStart)
    }

    /// The indentation of the closing label, when the line at
    /// `line_start` starts with it.
    fn find_heredoc_close(
        &mut self,
        line_start: usize,
        open_heredoc: &OpenHeredoc,
    ) -> Option<usize> {
        let mut label_offset = line_start;
        while matches!(self.read_byte_at(label_offset), b' ' | b'\t') {
            label_offset += 1;
        }
        let label_bytes = &self.code_bytes
            [open_heredoc.label_start..open_heredoc.label_start + open_heredoc.label_length];
        let label_end = label_offset + open_heredoc.label_length;
        if label_end >= self.code_bytes.len()
            || &self.code_bytes[label_offset..label_end] != label_bytes
            || is_label_byte(self.code_bytes[label_end])
        {
            return None;
        }
        let blank_bytes = &self.code_bytes[line_start..label_offset];
        if blank_bytes.contains(&b' ') && blank_bytes.contains(&b'\t') {
            self.token_fault = Some(MIXED_INDENTATION_FAULT);
        }
        Some(label_offset - line_start)
    }

    fn scan_heredoc_token(&mut self) -> TokenKind {
        self.scan_string_variable()
            .unwrap_or_else(|| self.scan_heredoc_text(true))
    }

    /// The text of a heredoc up to a variable, or of a nowdoc, up to the
    /// line of its closing label.
    fn scan_heredoc_text(&mut self, has_variables: bool) -> TokenKind {
        let start_offset = self.byte_offset;
        let Some(mut open_heredoc) = self.heredoc_items.last().copied() else {
            // Not reached: a heredoc is open in this state.
            return self.take_bytes(1, TokenKind::BadCharacter);
        };
        let mut scan_offset = start_offset;
        let mut text_end = None;
        while scan_offset < self.code_bytes.len() {
            let code_byte = self.code_bytes[scan_offset];
            let newline_length = self.find_newline_length(scan_offset);
            if newline_length > 0 {
                scan_offset += newline_length;
                if let Some(close_indentation) = self.find_heredoc_close(scan_offset, &open_heredoc)
                {
                    open_heredoc.close_indentation = close_indentation;
                    open_heredoc.uses_spaces = self.read_byte_at(scan_offset) == b' ';
                    text_end = Some(scan_offset - newline_length);
                    self.scan_state = ScanState::HeredocEnd;
                    break;
                }
            } else if has_variables && self.is_variable_start(scan_offset) {
                break;
            } else if has_variables
                && code_byte == b'\\'
                && !matches!(self.read_byte_at(scan_offset + 1), b'\n' | b'\r')
            {
                scan_offset += 2;
            } else {
                scan_offset += 1;
            }
        }
        self.byte_offset = scan_offset.min(self.code_bytes.len());
        open_heredoc.note_text_lines(
            self.code_bytes,
            start_offset,
            text_end.unwrap_or(self.byte_offset),
            text_end.is_some(),
        );
        if let Some(last_heredoc) = self.heredoc_items.last_mut() {
            *last_heredoc = open_heredoc;
        }
        if has_variables {
            self.check_unicode_escapes(start_offset, self.byte_offset);
        }
        TokenKind::StringPart
    }

    fn scan_heredoc_end(&mut self) -> TokenKind {
        self.scan_state = ScanState::InScript;
        if let Some(open_heredoc) = self.heredoc_items.pop() {
            if let Some(indentation_fault) = open_heredoc.find_indentation_fault() {
                self.token_fault = Some(indentation_fault);
            }
            self.byte_offset += open_heredoc.close_indentation + open_heredoc.label_length;
        }
        TokenKind::HeredocEnd
    }
}

/// PHP's name for each kind of text it splits in a way of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScanState {
    OutsideTags,
    InScript,
    PropertyName,
    VariableName,
    VariableOffset,
    DoubleQuotes,
    BackQuotes,
    HeredocText,
    NowdocText,
    HeredocEnd,
}

const MIXED_INDENTATION_FAULT: &str = "a heredoc's lines are indented with tabs and spaces";

/// A heredoc or nowdoc whose closing label hasn't come yet.
#[derive(Debug, Clone, Copy)]
struct OpenHeredoc {
    label_start: usize,
    label_length: usize,
    /// How far the closing label is from the start of its line, once
    /// known, and whether with spaces.
    close_indentation: usize,
    uses_spaces: bool,
    /// Of the lines so far that are not blank, the least indentation;
    /// of all, the first place in one that is a tab, and a space.
    least_indentation: usize,
    first_tab: usize,
    first_space: usize,
}

impl OpenHeredoc {
    /// Every line must be indented as far as the closing label, and the
    /// same way.
    fn find_indentation_fault(&self) -> Option<&'static str> {
        let other_blank = if self.uses_spaces {
            self.first_tab
        } else {
            self.first_space
        };
        if self.close_indentation == 0 {
            None
        } else if self.least_indentation < self.close_indentation {
            Some("a heredoc's line is indented less than its closing label")
        } else if other_blank < self.close_indentation {
            Some(MIXED_INDENTATION_FAULT)
        } else {
            None
        }
    }

    /// Remembers how the lines of a piece of its text are indented.
    fn note_text_lines(
        &mut self,
        code_bytes: &[u8],
        start_offset: usize,
        end_offset: usize,
        is_last_text: bool,
    ) {
        let is_newline = |code_byte: &u8| matches!(code_byte, b'\n' | b'\r');
        let mut line_start = start_offset;
        if start_offset > 0 && !is_newline(&code_bytes[start_offset - 1]) {
            match code_bytes[start_offset..end_offset]
                .iter()
                .position(is_newline)
            {
                Some(line_length) => line_start += line_length + 1,
                None => return,
            }
        }
        loop {
            // After `\r\n`, or a blank line: nothing to look at.
            let blank_length = code_bytes[line_start..end_offset]
                .iter()
                .take_while(|code_byte| matches!(code_byte, b' ' | b'\t'))
                .count();
            for (blank_index, blank_byte) in code_bytes[line_start..line_start + blank_length]
                .iter()
                .enumerate()
            {
                let first_place = if *blank_byte == b'\t' {
                    &mut self.first_tab
                } else {
                    &mut self.first_space
                };
                *first_place = blank_index.min(*first_place);
            }
            let blank_end = line_start + blank_length;
            let is_blank_line = if blank_end == end_offset {
                is_last_text
            } else {
                is_newline(&code_bytes[blank_end])
            };
            if !is_blank_line {
                self.least_indentation = self.least_indentation.min(blank_length);
            }
            match code_bytes[blank_end..end_offset]
                .iter()
                .position(is_newline)
            {
                Some(line_length) => line_start = blank_end + line_length + 1,
                None => return,
            }
        }
    }
}

fn is_label_start(code_byte: u8) -> bool {
    code_byte.is_ascii_alphabetic() || code_byte == b'_' || code_byte >= 0x80
}

fn is_label_byte(code_byte: u8) -> bool {
    is_label_start(code_byte) || code_byte.is_ascii_digit()
}

/// The marks that are a token by themselves.
fn is_own_character(code_byte: u8) -> bool {
    b";:,.|^&+-/*=%!~$<>?@".contains(&code_byte)
}

/// The kind of a word: a keyword's, or a name's.
fn find_keyword_kind(word_bytes: &[u8]) -> TokenKind {
    const LONGEST_KEYWORD: usize = 15;
    if word_bytes.len() > LONGEST_KEYWORD {
        return TokenKind::PlainName;
    }
    let mut lower_bytes = [0; LONGEST_KEYWORD];
    let lower_word = &mut lower_bytes[..word_bytes.len()];
    lower_word.copy_from_slice(word_bytes);
    lower_word.make_ascii_lowercase();
    match &*lower_word {
        b"abstract" => TokenKind::AbstractWord,
        b"and" => TokenKind::LogicalAnd,
        b"array" => TokenKind::ArrayWord,
        b"as" => TokenKind::AsWord,
        b"break" => TokenKind::BreakWord,
        b"callable" => TokenKind::CallableWord,
        b"case" => TokenKind::CaseWord,
        b"catch" => TokenKind::CatchWord,
        b"class" => TokenKind::ClassWord,
        b"clone" => TokenKind::CloneWord,
        b"const" => TokenKind::ConstWord,
        b"continue" => TokenKind::ContinueWord,
        b"declare" => TokenKind::DeclareWord,
        b"default" => TokenKind::DefaultWord,
        b"die" | b"exit" => TokenKind::ExitWord,
        b"do" => TokenKind::DoWord,
        b"echo" => TokenKind::EchoWord,
        b"else" => TokenKind::ElseWord,
        b"elseif" => TokenKind::ElseifWord,
        b"empty" => TokenKind::EmptyWord,
        b"enddeclare" => TokenKind::EnddeclareWord,
        b"endfor" => TokenKind::EndforWord,
        b"endforeach" => TokenKind::EndforeachWord,
        b"endif" => TokenKind::EndifWord,
        b"endswitch" => TokenKind::EndswitchWord,
        b"endwhile" => TokenKind::EndwhileWord,
        b"enum" => TokenKind::EnumWord,
        b"eval" => TokenKind::EvalWord,
        b"extends" => TokenKind::ExtendsWord,
        b"final" => TokenKind::FinalWord,
        b"finally" => TokenKind::FinallyWord,
        b"fn" => TokenKind::FnWord,
        b"for" => TokenKind::ForWord,
        b"foreach" => TokenKind::ForeachWord,
        b"function" => TokenKind::FunctionWord,
        b"global" => TokenKind::GlobalWord,
        b"goto" => TokenKind::GotoWord,
        b"if" => TokenKind::IfWord,
        b"implements" => TokenKind::ImplementsWord,
        b"include" => TokenKind::IncludeWord,
        b"include_once" => TokenKind::IncludeOnceWord,
        b"instanceof" => TokenKind::InstanceofWord,
        b"insteadof" => TokenKind::InsteadofWord,
        b"interface" => TokenKind::InterfaceWord,
        b"isset" => TokenKind::IssetWord,
        b"list" => TokenKind::ListWord,
        b"match" => TokenKind::MatchWord,
        b"namespace" => TokenKind::NamespaceWord,
        b"new" => TokenKind::NewWord,
        b"or" => TokenKind::LogicalOr,
        b"print" => TokenKind::PrintWord,
        b"private" => TokenKind::PrivateWord,
        b"protected" => TokenKind::ProtectedWord,
        b"public" => TokenKind::PublicWord,
        b"readonly" => TokenKind::ReadonlyWord,
        b"require" => TokenKind::RequireWord,
        b"require_once" => TokenKind::RequireOnceWord,
        b"return" => TokenKind::ReturnWord,
        b"static" => TokenKind::StaticWord,
        b"switch" => TokenKind::SwitchWord,
        b"throw" => TokenKind::ThrowWord,
        b"trait" => TokenKind::TraitWord,
        b"try" => TokenKind::TryWord,
        b"unset" => TokenKind::UnsetWord,
        b"use" => TokenKind::UseWord,
        b"var" => TokenKind::VarWord,
        b"while" => TokenKind::WhileWord,
        b"xor" => TokenKind::LogicalXor,
        b"yield" => TokenKind::YieldWord,
        b"__class__" => TokenKind::ClassConstant,
        b"__dir__" => TokenKind::DirectoryConstant,
        b"__file__" => TokenKind::FileConstant,
        b"__function__" => TokenKind::FunctionConstant,
        b"__halt_compiler" => TokenKind::HaltCompiler,
        b"__line__" => TokenKind::LineConstant,
        b"__method__" => TokenKind::MethodConstant,
        b"__namespace__" => TokenKind::NamespaceConstant,
        b"__property__" => TokenKind::PropertyConstant,
        b"__trait__" => TokenKind::TraitConstant,
        _ => TokenKind::PlainName,
    }
}
