//! Token kinds, spans and source positions.

use std::ops::Range;

/// A byte range in the source file. PHP source is bytes, not UTF-8, so all
/// positions are byte offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SourceSpan {
    pub start_offset: u32,
    pub end_offset: u32,
}

impl SourceSpan {
    pub fn new(start_offset: usize, end_offset: usize) -> Self {
        debug_assert!(start_offset <= end_offset);
        Self {
            start_offset: start_offset as u32,
            end_offset: end_offset as u32,
        }
    }

    pub fn get_length(self) -> usize {
        (self.end_offset - self.start_offset) as usize
    }

    pub fn is_empty(self) -> bool {
        self.start_offset == self.end_offset
    }

    pub fn get_byte_range(self) -> Range<usize> {
        self.start_offset as usize..self.end_offset as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhpToken {
    pub token_kind: TokenKind,
    pub source_span: SourceSpan,
}

impl PhpToken {
    pub fn new(token_kind: TokenKind, source_span: SourceSpan) -> Self {
        Self {
            token_kind,
            source_span,
        }
    }

    /// The exact source bytes of this token.
    pub fn get_source_text<'a>(&self, source_bytes: &'a [u8]) -> &'a [u8] {
        &source_bytes[self.source_span.get_byte_range()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    // ---- Trivia (kept so the token stream is lossless) ----
    Whitespace,
    LineComment,
    BlockComment,
    DocComment,

    // ---- Template ----
    /// Text outside `<?php ... ?>`.
    InlineHtml,
    /// `<?php` plus one following whitespace character.
    OpenTag,
    /// `<?=`
    OpenTagWithEcho,
    /// `?>` plus one following newline.
    CloseTag,

    // ---- Names and literals ----
    /// `$name`
    Variable,
    /// `foo`, also any keyword used after `->` / `?->`.
    Identifier,
    /// `Foo\Bar`
    QualifiedName,
    /// `\Foo\Bar`
    FullyQualifiedName,
    /// `namespace\Foo`
    RelativeName,
    IntLiteral,
    FloatLiteral,
    /// `'...'`
    SingleQuotedString,
    /// `"..."`; interpolation is split out by the parser.
    DoubleQuotedString,
    /// `` `...` `` (shell exec)
    BacktickString,
    /// `<<<LABEL ... LABEL` (interpolated)
    Heredoc,
    /// `<<<'LABEL' ... LABEL` (raw)
    Nowdoc,

    // ---- Keywords (matched case-insensitively) ----
    Abstract,
    And,
    Array,
    As,
    Break,
    Callable,
    Case,
    Catch,
    Class,
    Clone,
    Const,
    Continue,
    Declare,
    Default,
    Do,
    Echo,
    Else,
    ElseIf,
    Empty,
    EndDeclare,
    EndFor,
    EndForeach,
    EndIf,
    EndSwitch,
    EndWhile,
    /// `enum`, only when followed by a name (it is a contextual keyword).
    Enum,
    Eval,
    /// `exit` or `die`
    Exit,
    Extends,
    Final,
    Finally,
    Fn,
    For,
    Foreach,
    Function,
    Global,
    Goto,
    HaltCompiler,
    If,
    Implements,
    Include,
    IncludeOnce,
    InstanceOf,
    InsteadOf,
    Interface,
    Isset,
    List,
    Match,
    Namespace,
    New,
    Or,
    Print,
    Private,
    /// `private(set)`
    PrivateSet,
    Protected,
    /// `protected(set)`
    ProtectedSet,
    Public,
    /// `public(set)` (PHP 8.4 asymmetric visibility)
    PublicSet,
    Readonly,
    Require,
    RequireOnce,
    Return,
    Static,
    Switch,
    Throw,
    Trait,
    Try,
    Unset,
    Use,
    Var,
    While,
    Xor,
    Yield,
    /// `yield from`, including the whitespace between the words.
    YieldFrom,

    // ---- Magic constants ----
    MagicClass,
    MagicDir,
    MagicFile,
    MagicFunction,
    MagicLine,
    MagicMethod,
    MagicNamespace,
    /// `__PROPERTY__` (PHP 8.4, inside property hooks)
    MagicProperty,
    MagicTrait,

    // ---- Casts: `(int)`, `( string )`, ...
    // The non-canonical spellings `(integer)`, `(boolean)`, `(double)` and
    // `(binary)` are deprecated in PHP 8.5 but still lexed as casts.
    IntCast,
    FloatCast,
    StringCast,
    BoolCast,
    ArrayCast,
    ObjectCast,
    UnsetCast,
    /// `(void)` (PHP 8.5)
    VoidCast,

    // ---- Punctuation and operators ----
    Semicolon,
    Comma,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Eq,
    Lt,
    Gt,
    Bang,
    Dot,
    Question,
    Colon,
    Amp,
    Pipe,
    Caret,
    Tilde,
    At,
    Dollar,
    Backslash,
    PlusPlus,
    MinusMinus,
    /// `->`
    Arrow,
    /// `?->`
    NullsafeArrow,
    /// `=>`
    DoubleArrow,
    /// `::`
    DoubleColon,
    EqEq,
    BangEq,
    /// `<>`
    LtGt,
    EqEqEq,
    BangEqEq,
    LtEq,
    GtEq,
    /// `<=>`
    Spaceship,
    AmpAmp,
    PipePipe,
    QuestionQuestion,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    DotEq,
    PercentEq,
    AmpEq,
    PipeEq,
    CaretEq,
    ShlEq,
    ShrEq,
    StarStarEq,
    QuestionQuestionEq,
    Shl,
    Shr,
    StarStar,
    /// `|>` (PHP 8.5 pipe operator)
    PipeGreater,
    /// `...`
    Ellipsis,
    /// `#[`
    AttributeStart,

    // ---- Special ----
    /// A byte the lexer could not understand. A diagnostic is also reported.
    Error,
    /// End of input. Always the last token, with an empty span.
    Eof,
}

impl TokenKind {
    /// Reserved words. Most of them may still be used as method, property,
    /// constant and named-argument names (`$q->list()`, `Foo::new()`).
    pub fn is_keyword(self) -> bool {
        use TokenKind::*;
        matches!(
            self,
            Abstract
                | And
                | Array
                | As
                | Break
                | Callable
                | Case
                | Catch
                | Class
                | Clone
                | Const
                | Continue
                | Declare
                | Default
                | Do
                | Echo
                | Else
                | ElseIf
                | Empty
                | EndDeclare
                | EndFor
                | EndForeach
                | EndIf
                | EndSwitch
                | EndWhile
                | Enum
                | Eval
                | Exit
                | Extends
                | Final
                | Finally
                | Fn
                | For
                | Foreach
                | Function
                | Global
                | Goto
                | HaltCompiler
                | If
                | Implements
                | Include
                | IncludeOnce
                | InstanceOf
                | InsteadOf
                | Interface
                | Isset
                | List
                | Match
                | Namespace
                | New
                | Or
                | Print
                | Private
                | Protected
                | Public
                | Readonly
                | Require
                | RequireOnce
                | Return
                | Static
                | Switch
                | Throw
                | Trait
                | Try
                | Unset
                | Use
                | Var
                | While
                | Xor
                | Yield
                | MagicClass
                | MagicDir
                | MagicFile
                | MagicFunction
                | MagicLine
                | MagicMethod
                | MagicNamespace
                | MagicProperty
                | MagicTrait
        )
    }

    /// Whitespace and comments: not meaningful to the parser.
    pub fn is_trivia(self) -> bool {
        matches!(
            self,
            TokenKind::Whitespace
                | TokenKind::LineComment
                | TokenKind::BlockComment
                | TokenKind::DocComment
        )
    }
}

impl TokenKind {
    /// The name PHP's `token_get_all()` gives this token, such as
    /// `T_VARIABLE`. Returns `None` for tokens PHP reports as plain
    /// one-character strings (`;`, `(`, `&`, ...).
    ///
    /// PHP splits interpolated strings and heredocs into several tokens,
    /// while nphp keeps each as a single token. For those, this returns the
    /// name of the non-interpolated form.
    pub fn get_php_name(self) -> Option<&'static str> {
        use TokenKind::*;
        Some(match self {
            Whitespace => "T_WHITESPACE",
            LineComment | BlockComment => "T_COMMENT",
            DocComment => "T_DOC_COMMENT",
            InlineHtml => "T_INLINE_HTML",
            OpenTag => "T_OPEN_TAG",
            OpenTagWithEcho => "T_OPEN_TAG_WITH_ECHO",
            CloseTag => "T_CLOSE_TAG",
            Variable => "T_VARIABLE",
            Identifier => "T_STRING",
            QualifiedName => "T_NAME_QUALIFIED",
            FullyQualifiedName => "T_NAME_FULLY_QUALIFIED",
            RelativeName => "T_NAME_RELATIVE",
            IntLiteral => "T_LNUMBER",
            FloatLiteral => "T_DNUMBER",
            SingleQuotedString | DoubleQuotedString | BacktickString | Heredoc | Nowdoc => {
                "T_CONSTANT_ENCAPSED_STRING"
            }
            Abstract => "T_ABSTRACT",
            And => "T_LOGICAL_AND",
            Array => "T_ARRAY",
            As => "T_AS",
            Break => "T_BREAK",
            Callable => "T_CALLABLE",
            Case => "T_CASE",
            Catch => "T_CATCH",
            Class => "T_CLASS",
            Clone => "T_CLONE",
            Const => "T_CONST",
            Continue => "T_CONTINUE",
            Declare => "T_DECLARE",
            Default => "T_DEFAULT",
            Do => "T_DO",
            Echo => "T_ECHO",
            Else => "T_ELSE",
            ElseIf => "T_ELSEIF",
            Empty => "T_EMPTY",
            EndDeclare => "T_ENDDECLARE",
            EndFor => "T_ENDFOR",
            EndForeach => "T_ENDFOREACH",
            EndIf => "T_ENDIF",
            EndSwitch => "T_ENDSWITCH",
            EndWhile => "T_ENDWHILE",
            Enum => "T_ENUM",
            Eval => "T_EVAL",
            Exit => "T_EXIT",
            Extends => "T_EXTENDS",
            Final => "T_FINAL",
            Finally => "T_FINALLY",
            Fn => "T_FN",
            For => "T_FOR",
            Foreach => "T_FOREACH",
            Function => "T_FUNCTION",
            Global => "T_GLOBAL",
            Goto => "T_GOTO",
            HaltCompiler => "T_HALT_COMPILER",
            If => "T_IF",
            Implements => "T_IMPLEMENTS",
            Include => "T_INCLUDE",
            IncludeOnce => "T_INCLUDE_ONCE",
            InstanceOf => "T_INSTANCEOF",
            InsteadOf => "T_INSTEADOF",
            Interface => "T_INTERFACE",
            Isset => "T_ISSET",
            List => "T_LIST",
            Match => "T_MATCH",
            Namespace => "T_NAMESPACE",
            New => "T_NEW",
            Or => "T_LOGICAL_OR",
            Print => "T_PRINT",
            Private => "T_PRIVATE",
            PrivateSet => "T_PRIVATE_SET",
            Protected => "T_PROTECTED",
            ProtectedSet => "T_PROTECTED_SET",
            Public => "T_PUBLIC",
            PublicSet => "T_PUBLIC_SET",
            Readonly => "T_READONLY",
            Require => "T_REQUIRE",
            RequireOnce => "T_REQUIRE_ONCE",
            Return => "T_RETURN",
            Static => "T_STATIC",
            Switch => "T_SWITCH",
            Throw => "T_THROW",
            Trait => "T_TRAIT",
            Try => "T_TRY",
            Unset => "T_UNSET",
            Use => "T_USE",
            Var => "T_VAR",
            While => "T_WHILE",
            Xor => "T_LOGICAL_XOR",
            Yield => "T_YIELD",
            YieldFrom => "T_YIELD_FROM",
            MagicClass => "T_CLASS_C",
            MagicDir => "T_DIR",
            MagicFile => "T_FILE",
            MagicFunction => "T_FUNC_C",
            MagicLine => "T_LINE",
            MagicMethod => "T_METHOD_C",
            MagicNamespace => "T_NS_C",
            MagicProperty => "T_PROPERTY_C",
            MagicTrait => "T_TRAIT_C",
            IntCast => "T_INT_CAST",
            FloatCast => "T_DOUBLE_CAST",
            StringCast => "T_STRING_CAST",
            BoolCast => "T_BOOL_CAST",
            ArrayCast => "T_ARRAY_CAST",
            ObjectCast => "T_OBJECT_CAST",
            UnsetCast => "T_UNSET_CAST",
            VoidCast => "T_VOID_CAST",
            Backslash => "T_NS_SEPARATOR",
            PlusPlus => "T_INC",
            MinusMinus => "T_DEC",
            Arrow => "T_OBJECT_OPERATOR",
            NullsafeArrow => "T_NULLSAFE_OBJECT_OPERATOR",
            DoubleArrow => "T_DOUBLE_ARROW",
            DoubleColon => "T_DOUBLE_COLON",
            EqEq => "T_IS_EQUAL",
            BangEq | LtGt => "T_IS_NOT_EQUAL",
            EqEqEq => "T_IS_IDENTICAL",
            BangEqEq => "T_IS_NOT_IDENTICAL",
            LtEq => "T_IS_SMALLER_OR_EQUAL",
            GtEq => "T_IS_GREATER_OR_EQUAL",
            Spaceship => "T_SPACESHIP",
            AmpAmp => "T_BOOLEAN_AND",
            PipePipe => "T_BOOLEAN_OR",
            QuestionQuestion => "T_COALESCE",
            PlusEq => "T_PLUS_EQUAL",
            MinusEq => "T_MINUS_EQUAL",
            StarEq => "T_MUL_EQUAL",
            SlashEq => "T_DIV_EQUAL",
            DotEq => "T_CONCAT_EQUAL",
            PercentEq => "T_MOD_EQUAL",
            AmpEq => "T_AND_EQUAL",
            PipeEq => "T_OR_EQUAL",
            CaretEq => "T_XOR_EQUAL",
            ShlEq => "T_SL_EQUAL",
            ShrEq => "T_SR_EQUAL",
            StarStarEq => "T_POW_EQUAL",
            QuestionQuestionEq => "T_COALESCE_EQUAL",
            Shl => "T_SL",
            Shr => "T_SR",
            StarStar => "T_POW",
            PipeGreater => "T_PIPE",
            Ellipsis => "T_ELLIPSIS",
            AttributeStart => "T_ATTRIBUTE",
            Semicolon | Comma | LParen | RParen | LBracket | RBracket | LBrace | RBrace | Plus
            | Minus | Star | Slash | Percent | Eq | Lt | Gt | Bang | Dot | Question | Colon
            | Amp | Pipe | Caret | Tilde | At | Dollar | Error | Eof => return None,
        })
    }
}

/// Look up a keyword, ignoring ASCII case like PHP does.
pub fn find_keyword_kind(word_text: &[u8]) -> Option<TokenKind> {
    use TokenKind::*;
    if word_text.len() > 15 {
        return None;
    }
    let lower_text = word_text.to_ascii_lowercase();
    Some(match lower_text.as_slice() {
        b"abstract" => Abstract,
        b"and" => And,
        b"array" => Array,
        b"as" => As,
        b"break" => Break,
        b"callable" => Callable,
        b"case" => Case,
        b"catch" => Catch,
        b"class" => Class,
        b"clone" => Clone,
        b"const" => Const,
        b"continue" => Continue,
        b"declare" => Declare,
        b"default" => Default,
        b"die" | b"exit" => Exit,
        b"do" => Do,
        b"echo" => Echo,
        b"else" => Else,
        b"elseif" => ElseIf,
        b"empty" => Empty,
        b"enddeclare" => EndDeclare,
        b"endfor" => EndFor,
        b"endforeach" => EndForeach,
        b"endif" => EndIf,
        b"endswitch" => EndSwitch,
        b"endwhile" => EndWhile,
        b"eval" => Eval,
        b"extends" => Extends,
        b"final" => Final,
        b"finally" => Finally,
        b"fn" => Fn,
        b"for" => For,
        b"foreach" => Foreach,
        b"function" => Function,
        b"global" => Global,
        b"goto" => Goto,
        b"__halt_compiler" => HaltCompiler,
        b"if" => If,
        b"implements" => Implements,
        b"include" => Include,
        b"include_once" => IncludeOnce,
        b"instanceof" => InstanceOf,
        b"insteadof" => InsteadOf,
        b"interface" => Interface,
        b"isset" => Isset,
        b"list" => List,
        b"match" => Match,
        b"namespace" => Namespace,
        b"new" => New,
        b"or" => Or,
        b"print" => Print,
        b"private" => Private,
        b"protected" => Protected,
        b"public" => Public,
        b"readonly" => Readonly,
        b"require" => Require,
        b"require_once" => RequireOnce,
        b"return" => Return,
        b"static" => Static,
        b"switch" => Switch,
        b"throw" => Throw,
        b"trait" => Trait,
        b"try" => Try,
        b"unset" => Unset,
        b"use" => Use,
        b"var" => Var,
        b"while" => While,
        b"xor" => Xor,
        b"yield" => Yield,
        b"__class__" => MagicClass,
        b"__dir__" => MagicDir,
        b"__file__" => MagicFile,
        b"__function__" => MagicFunction,
        b"__line__" => MagicLine,
        b"__method__" => MagicMethod,
        b"__namespace__" => MagicNamespace,
        b"__property__" => MagicProperty,
        b"__trait__" => MagicTrait,
        _ => return None,
    })
}

/// Converts byte offsets to 1-based line and column numbers for diagnostics.
pub struct LineIndex {
    line_start_items: Vec<u32>,
}

impl LineIndex {
    pub fn new(source_bytes: &[u8]) -> Self {
        let mut line_start_items = vec![0];
        line_start_items.extend(
            source_bytes
                .iter()
                .enumerate()
                .filter(|&(_, &current_byte)| current_byte == b'\n')
                .map(|(byte_index, _)| byte_index as u32 + 1),
        );
        Self { line_start_items }
    }

    /// Returns `(line, column)`, both 1-based. Columns count bytes.
    pub fn find_line_column(&self, byte_offset: u32) -> (u32, u32) {
        let zero_based_line = self
            .line_start_items
            .partition_point(|&line_start| line_start <= byte_offset)
            - 1;
        (
            zero_based_line as u32 + 1,
            byte_offset - self.line_start_items[zero_based_line] + 1,
        )
    }
}
