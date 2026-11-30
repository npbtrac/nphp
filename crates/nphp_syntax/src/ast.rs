//! The abstract syntax tree (AST) produced by the parser.
//!
//! Every node carries a [`Span`] pointing back into the source, so later
//! stages (the compiler, error messages) can report exact locations.
//!
//! PHP source is bytes, not necessarily UTF-8, so names and string contents
//! are stored as [`Bytes`].

use std::fmt;

use crate::token::Span;

// ---------------------------------------------------------------------------
// Basic building blocks
// ---------------------------------------------------------------------------

/// A byte string. Debug-prints as text for readability.
#[derive(Clone, PartialEq, Eq, Hash, Default)]
pub struct Bytes(pub Vec<u8>);

impl Bytes {
    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }

    pub fn eq_ignore_case(&self, other: &str) -> bool {
        self.0.eq_ignore_ascii_case(other.as_bytes())
    }
}

impl fmt::Debug for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", String::from_utf8_lossy(&self.0))
    }
}

impl From<&[u8]> for Bytes {
    fn from(b: &[u8]) -> Self {
        Bytes(b.to_vec())
    }
}

impl From<&str> for Bytes {
    fn from(s: &str) -> Self {
        Bytes(s.as_bytes().to_vec())
    }
}

/// A simple name: a variable name without `$`, a method, a property, a label...
#[derive(Debug, Clone, PartialEq)]
pub struct Ident {
    pub name: Bytes,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameKind {
    /// `Foo`
    Unqualified,
    /// `Foo\Bar`
    Qualified,
    /// `\Foo\Bar`
    FullyQualified,
    /// `namespace\Foo`
    Relative,
}

/// A class, function or constant name, exactly as written (not resolved).
#[derive(Debug, Clone, PartialEq)]
pub struct Name {
    pub kind: NameKind,
    /// The text as written, including any leading `\` or `namespace\`.
    pub text: Bytes,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub stmts: Vec<Stmt>,
}

// ---------------------------------------------------------------------------
// Statements
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    Expr(Expr),
    Echo(Vec<Expr>),
    /// Text outside `<?php ... ?>`.
    InlineHtml(Bytes),
    Return(Option<Expr>),
    Break(Option<Expr>),
    Continue(Option<Expr>),
    Global(Vec<Expr>),
    /// `static $a = 1, $b;` inside a function.
    StaticVars(Vec<StaticVar>),
    Unset(Vec<Expr>),
    If {
        cond: Expr,
        then: Vec<Stmt>,
        elseifs: Vec<(Expr, Vec<Stmt>)>,
        else_: Option<Vec<Stmt>>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    DoWhile {
        body: Vec<Stmt>,
        cond: Expr,
    },
    For {
        init: Vec<Expr>,
        cond: Vec<Expr>,
        step: Vec<Expr>,
        body: Vec<Stmt>,
    },
    Foreach {
        subject: Expr,
        key: Option<Expr>,
        value: Expr,
        by_ref: bool,
        body: Vec<Stmt>,
    },
    Switch {
        subject: Expr,
        cases: Vec<SwitchCase>,
    },
    Try {
        body: Vec<Stmt>,
        catches: Vec<Catch>,
        finally: Option<Vec<Stmt>>,
    },
    Block(Vec<Stmt>),
    Function(Box<FunctionDecl>),
    Class(Box<ClassDecl>),
    /// `namespace Foo;` (body `None`) or `namespace Foo { ... }`.
    Namespace {
        name: Option<Name>,
        body: Option<Vec<Stmt>>,
    },
    Use {
        kind: UseKind,
        items: Vec<UseItem>,
    },
    /// Top-level `const A = 1, B = 2;`
    Const {
        /// PHP 8.5 allows attributes on top-level constants.
        attributes: Vec<Attribute>,
        items: Vec<ConstItem>,
    },
    Declare {
        directives: Vec<(Ident, Expr)>,
        body: Option<Vec<Stmt>>,
    },
    Goto(Ident),
    Label(Ident),
    /// `__halt_compiler();` The data starts at `data_offset`.
    HaltCompiler {
        data_offset: u32,
    },
    /// An empty statement: `;`
    Nop,
    /// Placeholder after a syntax error.
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StaticVar {
    pub name: Ident,
    pub default: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SwitchCase {
    /// `None` for `default:`
    pub cond: Option<Expr>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Catch {
    pub types: Vec<Name>,
    /// Optional since PHP 8.0: `catch (Exception)`.
    pub var: Option<Ident>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UseKind {
    Normal,
    Function,
    Const,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UseItem {
    /// For group uses (`use A\{B, C}`), the full name (`A\B`).
    pub name: Name,
    pub alias: Option<Ident>,
    /// Set per item in mixed group uses: `use A\{B, function c}`.
    pub kind: UseKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConstItem {
    pub name: Ident,
    pub value: Expr,
}

// ---------------------------------------------------------------------------
// Declarations
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Attribute {
    pub name: Name,
    pub args: Vec<Arg>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Public,
    Protected,
    Private,
}

/// Modifiers on classes, members and promoted constructor parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub visibility: Option<Visibility>,
    /// PHP 8.4 asymmetric visibility: `private(set)`.
    pub set_visibility: Option<Visibility>,
    pub is_static: bool,
    pub is_abstract: bool,
    pub is_final: bool,
    pub is_readonly: bool,
    /// Declared with the legacy `var` keyword.
    pub is_var: bool,
}

impl Modifiers {
    pub fn is_empty(&self) -> bool {
        *self == Modifiers::default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    /// `int`, `self`, `Foo\Bar`, ...
    Named(Name),
    /// `?T`
    Nullable(Box<Type>),
    /// `A|B`
    Union(Vec<Type>),
    /// `A&B`
    Intersection(Vec<Type>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub attributes: Vec<Attribute>,
    /// Non-empty for promoted constructor parameters.
    pub modifiers: Modifiers,
    pub ty: Option<Type>,
    pub by_ref: bool,
    pub variadic: bool,
    pub name: Ident,
    pub default: Option<Expr>,
    /// Property hooks on a promoted parameter (PHP 8.4).
    pub hooks: Vec<PropertyHook>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FunctionDecl {
    pub attributes: Vec<Attribute>,
    /// Only used for methods.
    pub modifiers: Modifiers,
    pub by_ref: bool,
    pub name: Ident,
    pub params: Vec<Param>,
    pub return_type: Option<Type>,
    /// `None` for abstract and interface methods.
    pub body: Option<Vec<Stmt>>,
    pub doc_comment: Option<Bytes>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassKind {
    Class,
    Interface,
    Trait,
    Enum,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClassDecl {
    pub attributes: Vec<Attribute>,
    pub kind: ClassKind,
    pub modifiers: Modifiers,
    /// `None` for anonymous classes.
    pub name: Option<Ident>,
    /// Backing type of an enum: `enum Suit: string`.
    pub enum_type: Option<Type>,
    /// A class extends at most one class; an interface may extend several.
    pub extends: Vec<Name>,
    pub implements: Vec<Name>,
    pub members: Vec<ClassMember>,
    pub doc_comment: Option<Bytes>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClassMember {
    Const {
        attributes: Vec<Attribute>,
        modifiers: Modifiers,
        /// PHP 8.3 typed class constants.
        ty: Option<Type>,
        items: Vec<ConstItem>,
        span: Span,
    },
    Property {
        attributes: Vec<Attribute>,
        modifiers: Modifiers,
        ty: Option<Type>,
        items: Vec<PropertyItem>,
        doc_comment: Option<Bytes>,
        span: Span,
    },
    Method(Box<FunctionDecl>),
    TraitUse {
        traits: Vec<Name>,
        adaptations: Vec<TraitAdaptation>,
        span: Span,
    },
    EnumCase {
        attributes: Vec<Attribute>,
        name: Ident,
        value: Option<Expr>,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct PropertyItem {
    pub name: Ident,
    pub default: Option<Expr>,
    /// PHP 8.4 property hooks.
    pub hooks: Vec<PropertyHook>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PropertyHook {
    pub attributes: Vec<Attribute>,
    pub modifiers: Modifiers,
    pub by_ref: bool,
    /// `get` or `set`.
    pub name: Ident,
    pub params: Option<Vec<Param>>,
    pub body: HookBody,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HookBody {
    /// `get;` in an interface or abstract class.
    Abstract,
    /// `get => expr;`
    Expr(Expr),
    /// `get { ... }`
    Block(Vec<Stmt>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum TraitAdaptation {
    /// `[Trait::]method as [visibility] [alias];`
    Alias {
        trait_name: Option<Name>,
        method: Ident,
        visibility: Option<Visibility>,
        alias: Option<Ident>,
    },
    /// `Trait::method insteadof Other;`
    Precedence {
        trait_name: Name,
        method: Ident,
        insteadof: Vec<Name>,
    },
}

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    /// `$name`
    Variable(Bytes),
    /// `$$expr` or `${expr}`
    VariableVariable(Box<Expr>),
    /// A bare name: a constant (`PHP_EOL`, `true`, `null`), or the callee of
    /// a function call, or a class name in `Foo::bar()`.
    Name(Name),
    Int(i64),
    Float(f64),
    /// A string with no interpolation; escapes are already decoded.
    String(Bytes),
    /// `"a $b {$c}"` or a heredoc with interpolation.
    Interpolated(Vec<StringPart>),
    /// `` `ls $dir` ``
    ShellExec(Vec<StringPart>),
    MagicConst(MagicConst),
    /// `[...]` or `array(...)`. `None` items are skipped slots, only valid
    /// when destructuring: `[, $b] = $arr`.
    Array {
        items: Vec<Option<ArrayItem>>,
        short: bool,
    },
    /// `list(...)` destructuring.
    List(Vec<Option<ArrayItem>>),
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Assign {
        target: Box<Expr>,
        value: Box<Expr>,
    },
    /// `$a = &$b`
    AssignRef {
        target: Box<Expr>,
        value: Box<Expr>,
    },
    /// `$a += 1`, `$a ??= 1`, ...
    CompoundAssign {
        op: BinaryOp,
        target: Box<Expr>,
        value: Box<Expr>,
    },
    IncDec {
        op: IncDecOp,
        expr: Box<Expr>,
    },
    /// `a ? b : c`, or `a ?: c` when `then` is `None`.
    Ternary {
        cond: Box<Expr>,
        then: Option<Box<Expr>>,
        else_: Box<Expr>,
    },
    Cast {
        kind: CastKind,
        expr: Box<Expr>,
    },
    InstanceOf {
        expr: Box<Expr>,
        class: Box<Expr>,
    },
    Isset(Vec<Expr>),
    Empty(Box<Expr>),
    Eval(Box<Expr>),
    Include {
        kind: IncludeKind,
        path: Box<Expr>,
    },
    /// `exit`, `exit(1)`, `die("msg")`
    Exit(Option<Box<Expr>>),
    Print(Box<Expr>),
    /// `clone $x`, or PHP 8.5 `clone($x, ['prop' => 1])`.
    Clone {
        expr: Box<Expr>,
        with: Option<Box<Expr>>,
    },
    Throw(Box<Expr>),
    Yield {
        key: Option<Box<Expr>>,
        value: Option<Box<Expr>>,
    },
    YieldFrom(Box<Expr>),
    /// `f(...)`; `callee` is a `Name` for direct calls.
    Call {
        callee: Box<Expr>,
        args: Args,
    },
    /// `$obj->name(...)` or `$obj?->name(...)`
    MethodCall {
        object: Box<Expr>,
        method: MemberName,
        args: Args,
        nullsafe: bool,
    },
    /// `$obj->name` or `$obj?->name`
    PropertyFetch {
        object: Box<Expr>,
        property: MemberName,
        nullsafe: bool,
    },
    /// `Foo::bar(...)`
    StaticCall {
        class: Box<Expr>,
        method: MemberName,
        args: Args,
    },
    /// `Foo::$bar`; `property` is a variable expression.
    StaticPropertyFetch {
        class: Box<Expr>,
        property: Box<Expr>,
    },
    /// `Foo::BAR`, `Foo::class`, or PHP 8.3 `Foo::{$name}`.
    ClassConstFetch {
        class: Box<Expr>,
        name: MemberName,
    },
    /// `$a[i]`, or `$a[]` (append) when `index` is `None`.
    ArrayDim {
        array: Box<Expr>,
        index: Option<Box<Expr>>,
    },
    /// `new Foo(...)`, `new $cls`, `new class {...}`
    New {
        class: NewClass,
        args: Option<Args>,
    },
    Closure(Box<Closure>),
    ArrowFn(Box<ArrowFn>),
    Match {
        subject: Box<Expr>,
        arms: Vec<MatchArm>,
    },
    /// Placeholder after a syntax error.
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StringPart {
    Literal(Bytes),
    Expr(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MagicConst {
    Class,
    Dir,
    File,
    Function,
    Line,
    Method,
    Namespace,
    Property,
    Trait,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArrayItem {
    pub key: Option<Expr>,
    pub value: Expr,
    pub by_ref: bool,
    /// `...$other`
    pub spread: bool,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    /// `!`
    Not,
    /// `-`
    Neg,
    /// `+`
    Plus,
    /// `~`
    BitNot,
    /// `@`
    Silence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Concat,
    Shl,
    Shr,
    BitAnd,
    BitOr,
    BitXor,
    /// `&&`
    And,
    /// `||`
    Or,
    /// `and`
    LogicalAnd,
    /// `or`
    LogicalOr,
    /// `xor`
    LogicalXor,
    Equal,
    NotEqual,
    Identical,
    NotIdentical,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Spaceship,
    /// `??`
    Coalesce,
    /// `|>` (PHP 8.5)
    Pipe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncDecOp {
    PreInc,
    PreDec,
    PostInc,
    PostDec,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastKind {
    Int,
    Float,
    String,
    Bool,
    Array,
    Object,
    Unset,
    /// `(void)` (PHP 8.5)
    Void,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncludeKind {
    Include,
    IncludeOnce,
    Require,
    RequireOnce,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MemberName {
    /// `->name`, `::name`
    Ident(Ident),
    /// `->$name`, `->{expr}`, `::{expr}`
    Expr(Box<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Args {
    List(Vec<Arg>),
    /// `f(...)`: a first-class callable.
    FirstClassCallable,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Arg {
    /// Named argument: `f(name: $v)`.
    pub name: Option<Ident>,
    pub value: Expr,
    /// `f(...$args)`
    pub spread: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NewClass {
    /// `new Foo`, `new $cls`, `new (expr)`
    Expr(Box<Expr>),
    /// `new class(...) { ... }`
    Anonymous(Box<ClassDecl>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Closure {
    pub attributes: Vec<Attribute>,
    pub is_static: bool,
    pub by_ref: bool,
    pub params: Vec<Param>,
    pub uses: Vec<ClosureUse>,
    pub return_type: Option<Type>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClosureUse {
    pub name: Ident,
    pub by_ref: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArrowFn {
    pub attributes: Vec<Attribute>,
    pub is_static: bool,
    pub by_ref: bool,
    pub params: Vec<Param>,
    pub return_type: Option<Type>,
    pub body: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    /// `None` for `default`.
    pub conds: Option<Vec<Expr>>,
    pub body: Expr,
    pub span: Span,
}
