//! The abstract syntax tree (AST) produced by the parser.
//!
//! Every node carries a [`SourceSpan`] pointing back into the source, so later
//! stages (the compiler, error messages) can report exact locations.
//!
//! PHP source is bytes, not necessarily UTF-8, so names and string contents
//! are stored as [`ByteString`].

use std::fmt;

use crate::php_token::SourceSpan;

// ---------------------------------------------------------------------------
// Basic building blocks
// ---------------------------------------------------------------------------

/// A byte string. Debug-prints as text for readability.
#[derive(Clone, PartialEq, Eq, Hash, Default)]
pub struct ByteString(pub Vec<u8>);

impl ByteString {
    pub fn get_byte_slice(&self) -> &[u8] {
        &self.0
    }

    pub fn matches_ignoring_case(&self, other_text: &str) -> bool {
        self.0.eq_ignore_ascii_case(other_text.as_bytes())
    }
}

impl fmt::Debug for ByteString {
    fn fmt(&self, output_formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(output_formatter, "{:?}", String::from_utf8_lossy(&self.0))
    }
}

impl From<&[u8]> for ByteString {
    fn from(byte_slice: &[u8]) -> Self {
        ByteString(byte_slice.to_vec())
    }
}

impl From<&str> for ByteString {
    fn from(string_slice: &str) -> Self {
        ByteString(string_slice.as_bytes().to_vec())
    }
}

/// A simple name: a variable name without `$`, a method, a property, a label...
#[derive(Debug, Clone, PartialEq)]
pub struct IdentNode {
    pub name_text: ByteString,
    pub source_span: SourceSpan,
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
pub struct NameNode {
    pub name_kind: NameKind,
    /// The text as written, including any leading `\` or `namespace\`.
    pub name_text: ByteString,
    pub source_span: SourceSpan,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SourceFile {
    pub stmt_items: Vec<StmtNode>,
}

impl SourceFile {
    /// PHP skips a `#!` first line of every file it compiles, the main
    /// script and included ones: the text before `<?php` loses that line
    /// (the line numbers stay those of the file).
    pub fn skip_shebang_line(&mut self) {
        let Some(first_stmt) = self.stmt_items.first_mut() else {
            return;
        };
        if first_stmt.source_span.start_offset != 0 {
            return;
        }
        let StmtKind::InlineHtml(html_text) = &mut first_stmt.stmt_kind else {
            return;
        };
        if !html_text.0.starts_with(b"#!") {
            return;
        }
        let line_end = html_text
            .0
            .iter()
            .position(|html_byte| *html_byte == b'\n')
            .map_or(html_text.0.len(), |newline_index| newline_index + 1);
        html_text.0.drain(..line_end);
        if html_text.0.is_empty() {
            self.stmt_items.remove(0);
        }
    }
}

// ---------------------------------------------------------------------------
// Statements
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct StmtNode {
    pub stmt_kind: StmtKind,
    pub source_span: SourceSpan,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    Expr(ExprNode),
    Echo(Vec<ExprNode>),
    /// Text outside `<?php ... ?>`.
    InlineHtml(ByteString),
    Return(Option<ExprNode>),
    Break(Option<ExprNode>),
    Continue(Option<ExprNode>),
    Global(Vec<ExprNode>),
    /// `static $a = 1, $b;` inside a function.
    StaticVars(Vec<StaticVar>),
    Unset(Vec<ExprNode>),
    If {
        condition_expr: ExprNode,
        then_items: Vec<StmtNode>,
        elseif_items: Vec<(ExprNode, Vec<StmtNode>)>,
        else_items: Option<Vec<StmtNode>>,
    },
    While {
        condition_expr: ExprNode,
        body_items: Vec<StmtNode>,
    },
    DoWhile {
        body_items: Vec<StmtNode>,
        condition_expr: ExprNode,
    },
    For {
        init_items: Vec<ExprNode>,
        condition_items: Vec<ExprNode>,
        step_items: Vec<ExprNode>,
        body_items: Vec<StmtNode>,
    },
    Foreach {
        subject_expr: ExprNode,
        key_expr: Option<ExprNode>,
        value_expr: ExprNode,
        by_ref: bool,
        body_items: Vec<StmtNode>,
    },
    Switch {
        subject_expr: ExprNode,
        case_items: Vec<SwitchCase>,
    },
    Try {
        body_items: Vec<StmtNode>,
        catch_items: Vec<CatchClause>,
        finally_items: Option<Vec<StmtNode>>,
    },
    Block(Vec<StmtNode>),
    Function(Box<FunctionDecl>),
    Class(Box<ClassDecl>),
    /// `namespace Foo;` (body `None`) or `namespace Foo { ... }`.
    Namespace {
        namespace_name: Option<NameNode>,
        body_items: Option<Vec<StmtNode>>,
    },
    Use {
        use_kind: UseKind,
        use_items: Vec<UseItem>,
    },
    /// Top-level `const A = 1, B = 2;`
    Const {
        /// PHP 8.5 allows attributes on top-level constants.
        attribute_items: Vec<AttributeNode>,
        const_items: Vec<ConstItem>,
    },
    Declare {
        directive_items: Vec<(IdentNode, ExprNode)>,
        body_items: Option<Vec<StmtNode>>,
    },
    Goto(IdentNode),
    Label(IdentNode),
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
    pub var_name: IdentNode,
    pub default_value: Option<ExprNode>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SwitchCase {
    /// `None` for `default:`
    pub case_condition: Option<ExprNode>,
    pub body_items: Vec<StmtNode>,
    pub source_span: SourceSpan,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CatchClause {
    pub type_items: Vec<NameNode>,
    /// Optional since PHP 8.0: `catch (Exception)`.
    pub var_name: Option<IdentNode>,
    pub body_items: Vec<StmtNode>,
    pub source_span: SourceSpan,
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
    pub imported_name: NameNode,
    pub alias_name: Option<IdentNode>,
    /// Set per item in mixed group uses: `use A\{B, function c}`.
    pub use_kind: UseKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConstItem {
    pub const_name: IdentNode,
    pub value_expr: ExprNode,
}

// ---------------------------------------------------------------------------
// Declarations
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct AttributeNode {
    pub attribute_name: NameNode,
    pub arg_items: Vec<ArgNode>,
    pub source_span: SourceSpan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberVisibility {
    Public,
    Protected,
    Private,
}

/// Modifiers on classes, members and promoted constructor parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ModifierSet {
    pub access_visibility: Option<MemberVisibility>,
    /// PHP 8.4 asymmetric visibility: `private(set)`.
    pub set_visibility: Option<MemberVisibility>,
    pub is_static: bool,
    pub is_abstract: bool,
    pub is_final: bool,
    pub is_readonly: bool,
    /// Declared with the legacy `var` keyword.
    pub is_var: bool,
}

impl ModifierSet {
    pub fn is_empty(&self) -> bool {
        *self == ModifierSet::default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypeNode {
    /// `int`, `self`, `Foo\Bar`, ...
    Named(NameNode),
    /// `?T`
    Nullable(Box<TypeNode>),
    /// `A|B`
    Union(Vec<TypeNode>),
    /// `A&B`
    Intersection(Vec<TypeNode>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParamNode {
    pub attribute_items: Vec<AttributeNode>,
    /// Non-empty for promoted constructor parameters.
    pub modifier_set: ModifierSet,
    pub param_type: Option<TypeNode>,
    pub by_ref: bool,
    pub is_variadic: bool,
    pub param_name: IdentNode,
    pub default_value: Option<ExprNode>,
    /// Property hooks on a promoted parameter (PHP 8.4).
    pub hook_items: Vec<PropertyHook>,
    pub source_span: SourceSpan,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FunctionDecl {
    pub attribute_items: Vec<AttributeNode>,
    /// Only used for methods.
    pub modifier_set: ModifierSet,
    pub by_ref: bool,
    pub function_name: IdentNode,
    pub param_items: Vec<ParamNode>,
    pub return_type: Option<TypeNode>,
    /// `None` for abstract and interface methods.
    pub body_items: Option<Vec<StmtNode>>,
    pub doc_comment: Option<ByteString>,
    pub source_span: SourceSpan,
    /// The body uses `yield`: calling the function makes a generator.
    pub is_generator: bool,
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
    pub attribute_items: Vec<AttributeNode>,
    pub class_kind: ClassKind,
    pub modifier_set: ModifierSet,
    /// `None` for anonymous classes.
    pub class_name: Option<IdentNode>,
    /// Backing type of an enum: `enum Suit: string`.
    pub enum_type: Option<TypeNode>,
    /// A class extends at most one class; an interface may extend several.
    pub parent_name_items: Vec<NameNode>,
    pub interface_name_items: Vec<NameNode>,
    pub member_items: Vec<ClassMember>,
    pub doc_comment: Option<ByteString>,
    pub source_span: SourceSpan,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClassMember {
    Const {
        attribute_items: Vec<AttributeNode>,
        modifier_set: ModifierSet,
        /// PHP 8.3 typed class constants.
        const_type: Option<TypeNode>,
        const_items: Vec<ConstItem>,
        source_span: SourceSpan,
    },
    Property {
        attribute_items: Vec<AttributeNode>,
        modifier_set: ModifierSet,
        property_type: Option<TypeNode>,
        property_items: Vec<PropertyItem>,
        doc_comment: Option<ByteString>,
        source_span: SourceSpan,
    },
    Method(Box<FunctionDecl>),
    TraitUse {
        trait_name_items: Vec<NameNode>,
        adaptation_items: Vec<TraitAdaptation>,
        source_span: SourceSpan,
    },
    EnumCase {
        attribute_items: Vec<AttributeNode>,
        case_name: IdentNode,
        value_expr: Option<ExprNode>,
        source_span: SourceSpan,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct PropertyItem {
    pub property_name: IdentNode,
    pub default_value: Option<ExprNode>,
    /// PHP 8.4 property hooks.
    pub hook_items: Vec<PropertyHook>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PropertyHook {
    pub attribute_items: Vec<AttributeNode>,
    pub modifier_set: ModifierSet,
    pub by_ref: bool,
    /// `get` or `set`.
    pub hook_name: IdentNode,
    pub param_items: Option<Vec<ParamNode>>,
    pub hook_body: HookBody,
    pub source_span: SourceSpan,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HookBody {
    /// `get;` in an interface or abstract class.
    Abstract,
    /// `get => expr;`
    Expr(ExprNode),
    /// `get { ... }`
    Block(Vec<StmtNode>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum TraitAdaptation {
    /// `[Trait::]method as [visibility] [alias];`
    Alias {
        trait_name: Option<NameNode>,
        method_name: IdentNode,
        /// `as protected`, `as final` (PHP 8.3), `as private g`.
        alias_modifier_set: ModifierSet,
        alias_name: Option<IdentNode>,
    },
    /// `Trait::method insteadof Other;`
    Precedence {
        trait_name: NameNode,
        method_name: IdentNode,
        insteadof_items: Vec<NameNode>,
    },
}

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct ExprNode {
    pub expr_kind: ExprKind,
    pub source_span: SourceSpan,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    /// `$name`
    Variable(ByteString),
    /// `$$expr` or `${expr}`
    VariableVariable(Box<ExprNode>),
    /// A bare name: a constant (`PHP_EOL`, `true`, `null`), or the callee of
    /// a function call, or a class name in `Foo::bar()`.
    Name(NameNode),
    Int(i64),
    Float(f64),
    /// A string with no interpolation; escapes are already decoded.
    String(ByteString),
    /// `"a $b {$c}"` or a heredoc with interpolation.
    Interpolated(Vec<StringPart>),
    /// `` `ls $dir` ``
    ShellExec(Vec<StringPart>),
    MagicConst(MagicConst),
    /// `[...]` or `array(...)`. `None` items are skipped slots, only valid
    /// when destructuring: `[, $b] = $arr`.
    Array {
        array_items: Vec<Option<ArrayItem>>,
        is_short: bool,
    },
    /// `list(...)` destructuring.
    List(Vec<Option<ArrayItem>>),
    Unary {
        unary_op: UnaryOp,
        operand_expr: Box<ExprNode>,
    },
    Binary {
        binary_op: BinaryOp,
        left_expr: Box<ExprNode>,
        right_expr: Box<ExprNode>,
    },
    Assign {
        target_expr: Box<ExprNode>,
        value_expr: Box<ExprNode>,
    },
    /// `$a = &$b`
    AssignRef {
        target_expr: Box<ExprNode>,
        value_expr: Box<ExprNode>,
    },
    /// `$a += 1`, `$a ??= 1`, ...
    CompoundAssign {
        binary_op: BinaryOp,
        target_expr: Box<ExprNode>,
        value_expr: Box<ExprNode>,
    },
    IncDec {
        inc_dec_op: IncDecOp,
        operand_expr: Box<ExprNode>,
    },
    /// `a ? b : c`, or `a ?: c` when `then_expr` is `None`.
    Ternary {
        condition_expr: Box<ExprNode>,
        then_expr: Option<Box<ExprNode>>,
        else_expr: Box<ExprNode>,
    },
    Cast {
        cast_kind: CastKind,
        operand_expr: Box<ExprNode>,
    },
    InstanceOf {
        operand_expr: Box<ExprNode>,
        class_expr: Box<ExprNode>,
    },
    Isset(Vec<ExprNode>),
    Empty(Box<ExprNode>),
    Eval(Box<ExprNode>),
    Include {
        include_kind: IncludeKind,
        path_expr: Box<ExprNode>,
    },
    /// `exit`, `exit(1)`, `die("msg")`
    Exit(Option<Box<ExprNode>>),
    Print(Box<ExprNode>),
    /// `clone $x`, or PHP 8.5 `clone($x, ['prop' => 1])`.
    Clone {
        operand_expr: Box<ExprNode>,
        with_expr: Option<Box<ExprNode>>,
    },
    Throw(Box<ExprNode>),
    Yield {
        key_expr: Option<Box<ExprNode>>,
        value_expr: Option<Box<ExprNode>>,
    },
    YieldFrom(Box<ExprNode>),
    /// `f(...)`; `callee_expr` is a `Name` for direct calls.
    Call {
        callee_expr: Box<ExprNode>,
        arg_items: ArgItemList,
    },
    /// `$obj->name(...)` or `$obj?->name(...)`
    MethodCall {
        object_expr: Box<ExprNode>,
        method_name: MemberName,
        arg_items: ArgItemList,
        is_nullsafe: bool,
    },
    /// `$obj->name` or `$obj?->name`
    PropertyFetch {
        object_expr: Box<ExprNode>,
        property_name: MemberName,
        is_nullsafe: bool,
    },
    /// `Foo::bar(...)`
    StaticCall {
        class_expr: Box<ExprNode>,
        method_name: MemberName,
        arg_items: ArgItemList,
    },
    /// `Foo::$bar`; `property_expr` is a variable expression.
    StaticPropertyFetch {
        class_expr: Box<ExprNode>,
        property_expr: Box<ExprNode>,
    },
    /// `Foo::BAR`, `Foo::class`, or PHP 8.3 `Foo::{$name}`.
    ClassConstFetch {
        class_expr: Box<ExprNode>,
        const_name: MemberName,
    },
    /// `$a[i]`, or `$a[]` (append) when `index_expr` is `None`.
    ArrayDim {
        array_expr: Box<ExprNode>,
        index_expr: Option<Box<ExprNode>>,
    },
    /// `new Foo(...)`, `new $cls`, `new class {...}`
    New {
        new_class: NewClass,
        arg_items: Option<ArgItemList>,
    },
    Closure(Box<ClosureNode>),
    ArrowFn(Box<ArrowFn>),
    Match {
        subject_expr: Box<ExprNode>,
        arm_items: Vec<MatchArm>,
    },
    /// Placeholder after a syntax error.
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StringPart {
    Literal(ByteString),
    Expr(ExprNode),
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
    pub key_expr: Option<ExprNode>,
    pub value_expr: ExprNode,
    pub by_ref: bool,
    /// `...$other`
    pub is_spread: bool,
    pub source_span: SourceSpan,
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
    Ident(IdentNode),
    /// `->$name`, `->{expr}`, `::{expr}`
    Expr(Box<ExprNode>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ArgItemList {
    List(Vec<ArgNode>),
    /// `f(...)`: a first-class callable.
    FirstClassCallable,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArgNode {
    /// Named argument: `f(name: $v)`.
    pub arg_name: Option<IdentNode>,
    pub value_expr: ExprNode,
    /// `f(...$args)`
    pub is_spread: bool,
    pub source_span: SourceSpan,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NewClass {
    /// `new Foo`, `new $cls`, `new (expr)`
    Expr(Box<ExprNode>),
    /// `new class(...) { ... }`
    Anonymous(Box<ClassDecl>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClosureNode {
    pub attribute_items: Vec<AttributeNode>,
    pub is_static: bool,
    pub by_ref: bool,
    pub param_items: Vec<ParamNode>,
    pub use_items: Vec<ClosureUse>,
    pub return_type: Option<TypeNode>,
    pub body_items: Vec<StmtNode>,
    /// The body uses `yield`.
    pub is_generator: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClosureUse {
    pub var_name: IdentNode,
    pub by_ref: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArrowFn {
    pub attribute_items: Vec<AttributeNode>,
    pub is_static: bool,
    pub by_ref: bool,
    pub param_items: Vec<ParamNode>,
    pub return_type: Option<TypeNode>,
    pub body_expr: ExprNode,
    /// The body uses `yield`.
    pub is_generator: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    /// `None` for `default`.
    pub condition_items: Option<Vec<ExprNode>>,
    pub body_expr: ExprNode,
    pub source_span: SourceSpan,
}
