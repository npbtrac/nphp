//! Token kinds, spans and source positions.

use std::ops::Range;

/// A byte range in the source file. PHP source is bytes, not UTF-8, so all
/// positions are byte offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        debug_assert!(start <= end);
        Self { start: start as u32, end: end as u32 }
    }

    pub fn len(self) -> usize {
        (self.end - self.start) as usize
    }

    pub fn is_empty(self) -> bool {
        self.start == self.end
    }

    pub fn range(self) -> Range<usize> {
        self.start as usize..self.end as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    pub fn new(kind: TokenKind, span: Span) -> Self {
        Self { kind, span }
    }

    /// The exact source bytes of this token.
    pub fn text<'a>(&self, src: &'a [u8]) -> &'a [u8] {
        &src[self.span.range()]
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
    Protected,
    Public,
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

    // ---- Magic constants ----
    MagicClass,
    MagicDir,
    MagicFile,
    MagicFunction,
    MagicLine,
    MagicMethod,
    MagicNamespace,
    MagicTrait,

    // ---- Casts: `(int)`, `( string )`, ... ----
    IntCast,
    FloatCast,
    StringCast,
    BoolCast,
    ArrayCast,
    ObjectCast,
    UnsetCast,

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

/// Look up a keyword, ignoring ASCII case like PHP does.
pub fn keyword(text: &[u8]) -> Option<TokenKind> {
    use TokenKind::*;
    if text.len() > 15 {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    Some(match lower.as_slice() {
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
        b"__trait__" => MagicTrait,
        _ => return None,
    })
}

/// Converts byte offsets to 1-based line and column numbers for diagnostics.
pub struct LineIndex {
    line_starts: Vec<u32>,
}

impl LineIndex {
    pub fn new(src: &[u8]) -> Self {
        let mut line_starts = vec![0];
        line_starts.extend(
            src.iter()
                .enumerate()
                .filter(|&(_, &b)| b == b'\n')
                .map(|(i, _)| i as u32 + 1),
        );
        Self { line_starts }
    }

    /// Returns `(line, column)`, both 1-based. Columns count bytes.
    pub fn line_col(&self, offset: u32) -> (u32, u32) {
        let line = self.line_starts.partition_point(|&s| s <= offset) - 1;
        (line as u32 + 1, offset - self.line_starts[line] + 1)
    }
}
