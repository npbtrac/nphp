//! Expressions, parsed by precedence climbing.
//!
//! Each binary operator has a "binding power" taken from PHP's grammar
//! (`Zend/zend_language_parser.y`), from loosest to tightest:
//!
//! | level | operators                     | associativity |
//! |-------|-------------------------------|---------------|
//! | 1     | `or`                          | left          |
//! | 2     | `xor`                         | left          |
//! | 3     | `and`                         | left          |
//! | 4     | `=` `+=` ... (assignment)     | right         |
//! | 5     | `? :`                         | left          |
//! | 6     | `??`                          | right         |
//! | 7     | `\|\|`                        | left          |
//! | 8     | `&&`                          | left          |
//! | 9     | `\|`                          | left          |
//! | 10    | `^`                           | left          |
//! | 11    | `&`                           | left          |
//! | 12    | `==` `!=` `===` `!==` `<=>`   | none          |
//! | 13    | `<` `<=` `>` `>=`             | none          |
//! | 14    | `\|>` (PHP 8.5)               | left          |
//! | 15    | `.`                           | left          |
//! | 16    | `<<` `>>`                     | left          |
//! | 17    | `+` `-`                       | left          |
//! | 18    | `*` `/` `%`                   | left          |
//! | 19    | `instanceof`                  | none          |
//! | 20    | `**`                          | right         |
//!
//! Prefix operators sit between these: `!` binds looser than `instanceof`,
//! while `-`, `~`, casts and `@` bind tighter than everything but `**`.
//! Assignment is special: like in PHP's grammar, `$var = ...` binds to the
//! variable on its left whatever comes before it, so `!$a = f()` means
//! `!($a = f())`.

use super::Parser;
use crate::ast::*;
use crate::token::{Span, TokenKind as T};
use crate::version::PhpVersion;

/// Operand binding powers. A level-`n` operator binds at `2n` (left side).
const LOWEST: u8 = 0;
const ASSIGN: u8 = 8;
/// Operand of `print` and `yield`: looser than assignment and ternary, but
/// stops at `and`/`or`/`xor`.
const PRINT_OPERAND: u8 = ASSIGN;
/// Operand of `!`: takes `instanceof` and `**`.
const NOT_OPERAND: u8 = 38;
/// Operand of `-`, `+`, `~`, casts and `@`: takes only `**`.
const UNARY_OPERAND: u8 = 39;
/// Operand of `++`, `--`, `clone`: no binary operators at all.
const POSTFIX_ONLY: u8 = 100;

enum Infix {
    Binary(BinaryOp),
    Ternary,
    InstanceOf,
}

/// `(left binding power, right binding power, operator)`.
fn infix(kind: T) -> Option<(u8, u8, Infix)> {
    use BinaryOp::*;
    let left = |level: u8| (level * 2, level * 2 + 1);
    let right = |level: u8| (level * 2 + 1, level * 2);
    let (bp, op) = match kind {
        T::Or => (left(1), Infix::Binary(LogicalOr)),
        T::Xor => (left(2), Infix::Binary(LogicalXor)),
        T::And => (left(3), Infix::Binary(LogicalAnd)),
        T::Question => (left(5), Infix::Ternary),
        T::QuestionQuestion => (right(6), Infix::Binary(Coalesce)),
        T::PipePipe => (left(7), Infix::Binary(Or)),
        T::AmpAmp => (left(8), Infix::Binary(And)),
        T::Pipe => (left(9), Infix::Binary(BitOr)),
        T::Caret => (left(10), Infix::Binary(BitXor)),
        T::Amp => (left(11), Infix::Binary(BitAnd)),
        T::EqEq => (left(12), Infix::Binary(Equal)),
        T::BangEq | T::LtGt => (left(12), Infix::Binary(NotEqual)),
        T::EqEqEq => (left(12), Infix::Binary(Identical)),
        T::BangEqEq => (left(12), Infix::Binary(NotIdentical)),
        T::Spaceship => (left(12), Infix::Binary(Spaceship)),
        T::Lt => (left(13), Infix::Binary(Less)),
        T::LtEq => (left(13), Infix::Binary(LessEqual)),
        T::Gt => (left(13), Infix::Binary(Greater)),
        T::GtEq => (left(13), Infix::Binary(GreaterEqual)),
        T::PipeGreater => (left(14), Infix::Binary(Pipe)),
        T::Dot => (left(15), Infix::Binary(Concat)),
        T::Shl => (left(16), Infix::Binary(Shl)),
        T::Shr => (left(16), Infix::Binary(Shr)),
        T::Plus => (left(17), Infix::Binary(Add)),
        T::Minus => (left(17), Infix::Binary(Sub)),
        T::Star => (left(18), Infix::Binary(Mul)),
        T::Slash => (left(18), Infix::Binary(Div)),
        T::Percent => (left(18), Infix::Binary(Mod)),
        T::InstanceOf => (left(19), Infix::InstanceOf),
        T::StarStar => (right(20), Infix::Binary(Pow)),
        _ => return None,
    };
    Some((bp.0, bp.1, op))
}

/// Comparison operators can't be chained: `1 < 2 < 3` is a syntax error.
fn non_associative_level(kind: T) -> Option<u8> {
    match kind {
        T::EqEq | T::BangEq | T::LtGt | T::EqEqEq | T::BangEqEq | T::Spaceship => Some(12),
        T::Lt | T::LtEq | T::Gt | T::GtEq => Some(13),
        _ => None,
    }
}

fn compound_assign(kind: T) -> Option<BinaryOp> {
    use BinaryOp::*;
    Some(match kind {
        T::PlusEq => Add,
        T::MinusEq => Sub,
        T::StarEq => Mul,
        T::SlashEq => Div,
        T::PercentEq => Mod,
        T::StarStarEq => Pow,
        T::DotEq => Concat,
        T::ShlEq => Shl,
        T::ShrEq => Shr,
        T::AmpEq => BitAnd,
        T::PipeEq => BitOr,
        T::CaretEq => BitXor,
        T::QuestionQuestionEq => Coalesce,
        _ => return None,
    })
}

/// Whether a token can begin an expression.
fn can_start_expression(kind: T) -> bool {
    if infix(kind).is_some() {
        // Of the binary operators, only these are also prefix operators.
        return matches!(kind, T::Plus | T::Minus | T::Amp);
    }
    !matches!(
        kind,
        T::Semicolon
            | T::Comma
            | T::RParen
            | T::RBracket
            | T::RBrace
            | T::Colon
            | T::DoubleArrow
            | T::As
            | T::CloseTag
            | T::Eof
    ) && compound_assign(kind).is_none()
        && kind != T::Eq
}

fn is_assignable(expr: &Expr) -> bool {
    matches!(
        expr.kind,
        ExprKind::Variable(_)
            | ExprKind::VariableVariable(_)
            | ExprKind::ArrayDim { .. }
            | ExprKind::PropertyFetch { .. }
            | ExprKind::StaticPropertyFetch { .. }
            | ExprKind::List(_)
            | ExprKind::Array { .. }
    )
}

fn boxed(e: Expr) -> Box<Expr> {
    Box::new(e)
}

impl Parser<'_> {
    pub(super) fn expr(&mut self) -> Expr {
        self.expr_bp(LOWEST)
    }

    pub(super) fn expr_list(&mut self) -> Vec<Expr> {
        let mut exprs = vec![self.expr()];
        while self.eat(T::Comma) {
            exprs.push(self.expr());
        }
        exprs
    }

    /// An expression, or nothing before `;`, `?>` or end of file.
    pub(super) fn optional_expr(&mut self) -> Option<Expr> {
        (!matches!(self.peek(), T::Semicolon | T::CloseTag | T::Eof)).then(|| self.expr())
    }

    /// `( expr )`
    pub(super) fn paren_expr(&mut self) -> Expr {
        self.expect(T::LParen, "'('");
        let expr = self.expr();
        self.expect(T::RParen, "')'");
        expr
    }

    fn expr_bp(&mut self, min_bp: u8) -> Expr {
        if !self.enter() {
            return Expr {
                kind: ExprKind::Error,
                span: self.tok().span,
            };
        }
        let expr = super::grow_stack(|| self.expr_bp_inner(min_bp));
        self.leave();
        expr
    }

    fn expr_bp_inner(&mut self, min_bp: u8) -> Expr {
        // These context flags apply to this expression only, not to the
        // expressions nested inside it.
        let bare_list_ok = std::mem::take(&mut self.bare_list_ok);
        let void_ok = std::mem::take(&mut self.void_ok);
        if self.at(T::VoidCast) && !void_ok {
            let token = self.tok();
            self.error(
                token.span,
                "syntax error: (void) can only be used as a statement",
            );
        }
        let start = self.start();
        let mut lhs = self.prefix();
        if let ExprKind::List(_) = lhs.kind
            && !bare_list_ok
            && self.peek() != T::Eq
        {
            self.error(
                lhs.span,
                "syntax error: list() must be assigned to: list(...) = $value",
            );
        }
        loop {
            let kind = self.peek();

            // Assignment binds to the variable on its left regardless of
            // `min_bp`, matching PHP's grammar.
            if kind == T::Eq || compound_assign(kind).is_some() {
                if !is_assignable(&lhs) {
                    if matches!(lhs.kind, ExprKind::Error) {
                        break;
                    }
                    let token = self.tok();
                    self.error(token.span, "syntax error: cannot assign to this expression");
                }
                self.bump();
                let by_ref = kind == T::Eq && self.eat(T::Amp);
                let value = boxed(self.expr_bp(ASSIGN));
                let target = boxed(lhs);
                let kind = match compound_assign(kind) {
                    Some(op) => ExprKind::CompoundAssign { op, target, value },
                    None if by_ref => ExprKind::AssignRef { target, value },
                    None => ExprKind::Assign { target, value },
                };
                lhs = Expr {
                    kind,
                    span: self.span_from(start),
                };
                continue;
            }

            let Some((l_bp, r_bp, op)) = infix(kind) else {
                break;
            };
            if l_bp < min_bp {
                break;
            }
            let op_token = self.bump().kind;
            let kind = match op {
                Infix::Ternary => {
                    if self.eat(T::Colon) {
                        let else_ = self.expr_bp(r_bp);
                        ExprKind::Ternary {
                            cond: boxed(lhs),
                            then: None,
                            else_: boxed(else_),
                        }
                    } else {
                        let then = self.expr_bp(LOWEST);
                        self.expect(T::Colon, "':' in the ternary operator");
                        let else_ = self.expr_bp(r_bp);
                        if let ExprKind::Ternary { .. } = lhs.kind
                            && !self.src[lhs.span.range()].starts_with(b"(")
                        {
                            self.error(
                                self.span_from(start),
                                "unparenthesized nested ternary operators are not allowed; add parentheses",
                            );
                        }
                        ExprKind::Ternary {
                            cond: boxed(lhs),
                            then: Some(boxed(then)),
                            else_: boxed(else_),
                        }
                    }
                }
                Infix::InstanceOf => {
                    let class = self.expr_bp(r_bp);
                    ExprKind::InstanceOf {
                        expr: boxed(lhs),
                        class: boxed(class),
                    }
                }
                Infix::Binary(op) => {
                    let rhs = self.expr_bp(r_bp);
                    ExprKind::Binary {
                        op,
                        lhs: boxed(lhs),
                        rhs: boxed(rhs),
                    }
                }
            };
            lhs = Expr {
                kind,
                span: self.span_from(start),
            };

            if let Some(level) = non_associative_level(op_token)
                && non_associative_level(self.peek()) == Some(level)
            {
                let token = self.tok();
                self.error(token.span, "syntax error: comparison operators of the same kind cannot be chained; add parentheses");
            }
        }
        lhs
    }

    /// Prefix operators and keyword expressions, falling back to a primary
    /// expression with its postfix operators (`$a->b[0]()`).
    fn prefix(&mut self) -> Expr {
        let start = self.start();
        let token = self.tok();
        let kind = match token.kind {
            T::Bang => self.unary(UnaryOp::Not, NOT_OPERAND),
            T::Minus => self.unary(UnaryOp::Neg, UNARY_OPERAND),
            T::Plus => self.unary(UnaryOp::Plus, UNARY_OPERAND),
            T::Tilde => self.unary(UnaryOp::BitNot, UNARY_OPERAND),
            T::At => self.unary(UnaryOp::Silence, UNARY_OPERAND),
            T::VoidCast => {
                // `(void)` discards the whole expression after it.
                self.bump();
                ExprKind::Cast {
                    kind: CastKind::Void,
                    expr: boxed(self.expr_bp(LOWEST)),
                }
            }
            T::IntCast
            | T::FloatCast
            | T::StringCast
            | T::BoolCast
            | T::ArrayCast
            | T::ObjectCast
            | T::UnsetCast => {
                self.bump();
                let kind = match token.kind {
                    T::IntCast => CastKind::Int,
                    T::FloatCast => CastKind::Float,
                    T::StringCast => CastKind::String,
                    T::BoolCast => CastKind::Bool,
                    T::ArrayCast => CastKind::Array,
                    T::ObjectCast => CastKind::Object,
                    _ => CastKind::Unset,
                };
                if kind == CastKind::Unset {
                    self.error(token.span, "the (unset) cast is no longer supported");
                }
                ExprKind::Cast {
                    kind,
                    expr: boxed(self.expr_bp(UNARY_OPERAND)),
                }
            }
            T::PlusPlus | T::MinusMinus => {
                self.bump();
                let op = if token.kind == T::PlusPlus {
                    IncDecOp::PreInc
                } else {
                    IncDecOp::PreDec
                };
                ExprKind::IncDec {
                    op,
                    expr: boxed(self.expr_bp(POSTFIX_ONLY)),
                }
            }
            T::Print => {
                self.bump();
                ExprKind::Print(boxed(self.expr_bp(PRINT_OPERAND)))
            }
            T::Yield => {
                self.bump();
                // `yield` has a value only if an expression follows:
                // `yield * -1` is `(yield) * -1`, but `yield -1` yields -1.
                if !can_start_expression(self.peek()) {
                    ExprKind::Yield {
                        key: None,
                        value: None,
                    }
                } else {
                    let first = self.expr_bp(PRINT_OPERAND);
                    if self.eat(T::DoubleArrow) {
                        let value = self.expr_bp(PRINT_OPERAND);
                        ExprKind::Yield {
                            key: Some(boxed(first)),
                            value: Some(boxed(value)),
                        }
                    } else {
                        ExprKind::Yield {
                            key: None,
                            value: Some(boxed(first)),
                        }
                    }
                }
            }
            T::YieldFrom => {
                self.bump();
                ExprKind::YieldFrom(boxed(self.expr_bp(PRINT_OPERAND)))
            }
            T::Throw => {
                self.bump();
                ExprKind::Throw(boxed(self.expr_bp(LOWEST)))
            }
            T::Include | T::IncludeOnce | T::Require | T::RequireOnce => {
                self.bump();
                let kind = match token.kind {
                    T::Include => IncludeKind::Include,
                    T::IncludeOnce => IncludeKind::IncludeOnce,
                    T::Require => IncludeKind::Require,
                    _ => IncludeKind::RequireOnce,
                };
                ExprKind::Include {
                    kind,
                    path: boxed(self.expr_bp(LOWEST)),
                }
            }
            T::Clone => return self.clone_expr(),
            T::New => return self.new_expr(),
            T::Function | T::Fn | T::AttributeStart => return self.closure(),
            T::Static if matches!(self.peek_at(1), T::Function | T::Fn) => return self.closure(),
            T::Amp => {
                self.error(token.span, "syntax error: unexpected '&'");
                self.bump();
                return self.prefix();
            }
            _ => {
                let primary = self.primary();
                return self.postfix(primary, start);
            }
        };
        Expr {
            kind,
            span: self.span_from(start),
        }
    }

    /// A keyword used as a function name, such as `exit` in `exit(...)`.
    fn keyword_name(&self, token: crate::token::Token) -> Expr {
        let name = Name {
            kind: NameKind::Unqualified,
            text: Bytes::from(self.text(token)),
            span: token.span,
        };
        Expr {
            kind: ExprKind::Name(name),
            span: token.span,
        }
    }

    /// `$a`, `$$a` or `${expr}` with nothing after it (for `global`).
    pub(super) fn simple_variable(&mut self) -> Expr {
        self.primary()
    }

    fn unary(&mut self, op: UnaryOp, operand_bp: u8) -> ExprKind {
        self.bump();
        ExprKind::Unary {
            op,
            expr: boxed(self.expr_bp(operand_bp)),
        }
    }

    fn primary(&mut self) -> Expr {
        let start = self.start();
        let token = self.tok();
        let kind = match token.kind {
            T::Variable => {
                self.bump();
                ExprKind::Variable(Bytes::from(&self.text(token)[1..]))
            }
            T::Dollar => {
                self.bump();
                if self.eat(T::LBrace) {
                    let inner = self.expr();
                    self.expect(T::RBrace, "'}'");
                    ExprKind::VariableVariable(boxed(inner))
                } else if matches!(self.peek(), T::Variable | T::Dollar) {
                    ExprKind::VariableVariable(boxed(self.primary()))
                } else {
                    self.error_expected("a variable after '$'");
                    ExprKind::Error
                }
            }
            T::IntLiteral => {
                self.bump();
                let text = self.text(token);
                if is_invalid_octal(text) {
                    self.error(token.span, "syntax error: invalid numeric literal");
                }
                parse_int(text)
            }
            T::FloatLiteral => {
                self.bump();
                ExprKind::Float(parse_float(self.text(token)))
            }
            T::SingleQuotedString
            | T::DoubleQuotedString
            | T::Heredoc
            | T::Nowdoc
            | T::BacktickString => {
                self.bump();
                self.string_literal(token)
            }
            T::Identifier | T::QualifiedName | T::FullyQualifiedName | T::RelativeName => {
                self.bump();
                ExprKind::Name(self.name_from(token))
            }
            T::Readonly if self.peek_at(1) == T::LParen => {
                // A call to a function named `readonly`.
                self.bump();
                return self.keyword_name(token);
            }
            T::Static => {
                // `static::method()`, `new static`, `instanceof static`.
                self.bump();
                ExprKind::Name(self.name_from(token))
            }
            T::LParen => {
                self.bump();
                let inner = self.expr();
                self.expect(T::RParen, "')'");
                // Keep the parentheses in the span: it matters for checks
                // such as nested ternaries.
                return Expr {
                    kind: inner.kind,
                    span: self.span_from(start),
                };
            }
            T::LBracket => {
                self.bump();
                let items = self.array_items(T::RBracket);
                ExprKind::Array { items, short: true }
            }
            T::Array if self.peek_at(1) == T::LParen => {
                self.bump();
                self.bump();
                let items = self.array_items(T::RParen);
                ExprKind::Array {
                    items,
                    short: false,
                }
            }
            T::List => {
                self.bump();
                self.expect(T::LParen, "'('");
                ExprKind::List(self.array_items(T::RParen))
            }
            T::Isset => {
                self.bump();
                self.expect(T::LParen, "'('");
                let mut exprs = Vec::new();
                while !self.at(T::RParen) && !self.at(T::Eof) {
                    exprs.push(self.expr());
                    if !self.eat(T::Comma) {
                        break;
                    }
                }
                self.expect(T::RParen, "')'");
                ExprKind::Isset(exprs)
            }
            T::Empty => {
                self.bump();
                ExprKind::Empty(boxed(self.paren_expr()))
            }
            T::Eval => {
                self.bump();
                ExprKind::Eval(boxed(self.paren_expr()))
            }
            T::Exit => {
                self.bump();
                if !self.at(T::LParen) {
                    ExprKind::Exit(None)
                } else {
                    // Since PHP 8.4 exit() is a real function: `exit(...)`,
                    // named arguments and spreads are all allowed.
                    match self.args() {
                        Args::List(args) if args.is_empty() => ExprKind::Exit(None),
                        Args::List(args)
                            if args.len() == 1 && args[0].name.is_none() && !args[0].spread =>
                        {
                            ExprKind::Exit(Some(boxed(args.into_iter().next().unwrap().value)))
                        }
                        args => ExprKind::Call {
                            callee: boxed(self.keyword_name(token)),
                            args,
                        },
                    }
                }
            }
            T::Match => self.match_expr(),
            T::MagicClass
            | T::MagicDir
            | T::MagicFile
            | T::MagicFunction
            | T::MagicLine
            | T::MagicMethod
            | T::MagicNamespace
            | T::MagicProperty
            | T::MagicTrait => {
                self.bump();
                ExprKind::MagicConst(match token.kind {
                    T::MagicClass => MagicConst::Class,
                    T::MagicDir => MagicConst::Dir,
                    T::MagicFile => MagicConst::File,
                    T::MagicFunction => MagicConst::Function,
                    T::MagicLine => MagicConst::Line,
                    T::MagicMethod => MagicConst::Method,
                    T::MagicNamespace => MagicConst::Namespace,
                    T::MagicProperty => MagicConst::Property,
                    _ => MagicConst::Trait,
                })
            }
            _ => {
                self.error_expected("an expression");
                ExprKind::Error
            }
        };
        Expr {
            kind,
            span: self.span_from(start),
        }
    }

    /// `[i]`, `->x`, `?->x`, `::x`, `(args)`, `++`, `--` after a primary.
    fn postfix(&mut self, mut expr: Expr, start: u32) -> Expr {
        if matches!(expr.kind, ExprKind::Error) {
            return expr;
        }
        loop {
            let kind = match self.peek() {
                T::LBracket => {
                    self.bump();
                    let index = (!self.at(T::RBracket)).then(|| boxed(self.expr()));
                    self.expect(T::RBracket, "']'");
                    ExprKind::ArrayDim {
                        array: boxed(expr),
                        index,
                    }
                }
                T::Arrow | T::NullsafeArrow => {
                    let nullsafe = self.bump().kind == T::NullsafeArrow;
                    let member = self.member_name();
                    if self.at(T::LParen) {
                        let args = self.args();
                        ExprKind::MethodCall {
                            object: boxed(expr),
                            method: member,
                            args,
                            nullsafe,
                        }
                    } else {
                        ExprKind::PropertyFetch {
                            object: boxed(expr),
                            property: member,
                            nullsafe,
                        }
                    }
                }
                T::DoubleColon => {
                    self.bump();
                    self.static_member(expr)
                }
                T::LParen => {
                    let args = self.args();
                    ExprKind::Call {
                        callee: boxed(expr),
                        args,
                    }
                }
                T::PlusPlus | T::MinusMinus => {
                    let op = if self.bump().kind == T::PlusPlus {
                        IncDecOp::PostInc
                    } else {
                        IncDecOp::PostDec
                    };
                    let kind = ExprKind::IncDec {
                        op,
                        expr: boxed(expr),
                    };
                    return Expr {
                        kind,
                        span: self.span_from(start),
                    };
                }
                _ => return expr,
            };
            expr = Expr {
                kind,
                span: self.span_from(start),
            };
        }
    }

    /// After `Foo::`: a constant, `class`, a static property or a static call.
    fn static_member(&mut self, class: Expr) -> ExprKind {
        let class = boxed(class);
        match self.peek() {
            T::Variable | T::Dollar => {
                let var = self.primary();
                if self.at(T::LParen) {
                    // `Foo::$method()` calls the method named by `$method`.
                    let args = self.args();
                    ExprKind::StaticCall {
                        class,
                        method: MemberName::Expr(boxed(var)),
                        args,
                    }
                } else {
                    ExprKind::StaticPropertyFetch {
                        class,
                        property: boxed(var),
                    }
                }
            }
            T::LBrace => {
                self.bump();
                let name = MemberName::Expr(boxed(self.expr()));
                self.expect(T::RBrace, "'}'");
                if self.at(T::LParen) {
                    let args = self.args();
                    ExprKind::StaticCall {
                        class,
                        method: name,
                        args,
                    }
                } else {
                    ExprKind::ClassConstFetch { class, name }
                }
            }
            _ => {
                let name = MemberName::Ident(self.ident_or_keyword("a member name after '::'"));
                if self.at(T::LParen) {
                    let args = self.args();
                    ExprKind::StaticCall {
                        class,
                        method: name,
                        args,
                    }
                } else {
                    ExprKind::ClassConstFetch { class, name }
                }
            }
        }
    }

    /// The name after `->` or `?->`.
    fn member_name(&mut self) -> MemberName {
        match self.peek() {
            T::Identifier => {
                let token = self.bump();
                MemberName::Ident(self.ident_from(token))
            }
            T::Variable | T::Dollar => MemberName::Expr(boxed(self.primary())),
            T::LBrace => {
                self.bump();
                let expr = self.expr();
                self.expect(T::RBrace, "'}'");
                MemberName::Expr(boxed(expr))
            }
            _ => {
                let ident = self.ident_or_keyword("a property or method name");
                MemberName::Ident(ident)
            }
        }
    }

    /// `(args)`, or `(...)` for a first-class callable.
    pub(super) fn args(&mut self) -> Args {
        self.expect(T::LParen, "'('");
        if self.at(T::Ellipsis) && self.peek_at(1) == T::RParen {
            self.bump();
            self.bump();
            return Args::FirstClassCallable;
        }
        let mut args = Vec::new();
        while !self.at(T::RParen) && !self.at(T::Eof) {
            let start = self.start();
            let spread = self.eat(T::Ellipsis);
            let name = (!spread
                && (self.at(T::Identifier) || self.peek().is_keyword())
                && self.peek_at(1) == T::Colon)
                .then(|| {
                    let name = self.ident_or_keyword("an argument name");
                    self.bump();
                    name
                });
            let value = self.expr();
            let is_error = matches!(value.kind, ExprKind::Error);
            args.push(Arg {
                name,
                value,
                spread,
                span: self.span_from(start),
            });
            if is_error || !self.eat(T::Comma) {
                break;
            }
        }
        if !self.expect(T::RParen, "')' to end the argument list") {
            self.skip_to_closing(T::LParen, T::RParen);
        }
        Args::List(args)
    }

    /// Error recovery inside a bracketed list: skip to the closing token at
    /// this nesting level, without passing a `;` or `{`.
    fn skip_to_closing(&mut self, open: T, close: T) {
        let mut depth = 0;
        loop {
            let kind = self.peek();
            if kind == T::Eof || kind == T::Semicolon || kind == T::LBrace {
                return;
            }
            self.bump();
            if kind == open {
                depth += 1;
            } else if kind == close {
                if depth == 0 {
                    return;
                }
                depth -= 1;
            }
        }
    }

    /// Items of `[...]`, `array(...)` or `list(...)`, up to `close`.
    fn array_items(&mut self, close: T) -> Vec<Option<ArrayItem>> {
        let mut items = Vec::new();
        loop {
            if self.at(close) || self.at(T::Eof) {
                break;
            }
            if self.eat(T::Comma) {
                // A skipped slot, as in `[, $second] = $pair`.
                items.push(None);
                continue;
            }
            let start = self.start();
            let item = if self.eat(T::Ellipsis) {
                ArrayItem {
                    key: None,
                    value: self.expr(),
                    by_ref: false,
                    spread: true,
                    span: Span::default(),
                }
            } else {
                let by_ref = self.eat(T::Amp);
                // Items may be nested destructuring: `list($a, list($b))`.
                self.bare_list_ok = true;
                let first = self.expr();
                if !by_ref && self.eat(T::DoubleArrow) {
                    let by_ref = self.eat(T::Amp);
                    self.bare_list_ok = true;
                    let value = self.expr();
                    ArrayItem {
                        key: Some(first),
                        value,
                        by_ref,
                        spread: false,
                        span: Span::default(),
                    }
                } else {
                    ArrayItem {
                        key: None,
                        value: first,
                        by_ref,
                        spread: false,
                        span: Span::default(),
                    }
                }
            };
            let is_error = matches!(item.value.kind, ExprKind::Error);
            items.push(Some(ArrayItem {
                span: self.span_from(start),
                ..item
            }));
            if is_error || !self.eat(T::Comma) {
                break;
            }
        }
        if !self.expect(close, if close == T::RBracket { "']'" } else { "')'" }) {
            let open = if close == T::RBracket {
                T::LBracket
            } else {
                T::LParen
            };
            self.skip_to_closing(open, close);
        }
        items
    }

    fn match_expr(&mut self) -> ExprKind {
        self.bump();
        let subject = boxed(self.paren_expr());
        let mut arms = Vec::new();
        self.expect(T::LBrace, "'{'");
        while !self.at(T::RBrace) && !self.at(T::Eof) {
            let start = self.start();
            let conds =
                if self.at(T::Default) && matches!(self.peek_at(1), T::DoubleArrow | T::Comma) {
                    self.bump();
                    self.eat(T::Comma);
                    None
                } else {
                    let mut conds = Vec::new();
                    loop {
                        conds.push(self.expr());
                        if !self.eat(T::Comma) || self.at(T::DoubleArrow) {
                            break;
                        }
                    }
                    Some(conds)
                };
            if !self.expect(T::DoubleArrow, "'=>'") {
                self.skip_to_closing(T::LBrace, T::RBrace);
                return ExprKind::Match { subject, arms };
            }
            let body = self.expr();
            arms.push(MatchArm {
                conds,
                body,
                span: self.span_from(start),
            });
            if !self.eat(T::Comma) {
                break;
            }
        }
        self.expect(T::RBrace, "'}'");
        ExprKind::Match { subject, arms }
    }

    /// `clone $x`, or PHP 8.5 `clone($x, ['prop' => $value])`.
    ///
    /// Parentheses after `clone` usually belong to the operand:
    /// `clone ($a)->b` clones `($a)->b`. They form PHP 8.5's function-call
    /// syntax only when they are clearly an argument list: a top-level comma
    /// (even trailing), `...`, or a named argument. That form can't be
    /// followed by `->` or `[`.
    fn clone_expr(&mut self) -> Expr {
        let start = self.start();
        let clone_token = self.bump();
        if !(self.at(T::LParen) && self.paren_group_is_arg_list()) {
            let expr = boxed(self.expr_bp(POSTFIX_ONLY));
            return Expr {
                kind: ExprKind::Clone { expr, with: None },
                span: self.span_from(start),
            };
        }
        let args = self.args();
        let span = self.span_from(start);
        if self.version < PhpVersion::Php85 {
            self.error(
                span,
                "syntax error: clone() with an argument list requires PHP 8.5",
            );
            return Expr {
                kind: ExprKind::Error,
                span,
            };
        }
        let simple = matches!(&args, Args::List(list)
            if !list.is_empty() && list.len() <= 2 && list.iter().all(|a| a.name.is_none() && !a.spread));
        let kind = match args {
            Args::List(args) if simple => {
                let mut args = args.into_iter();
                let expr = boxed(args.next().unwrap().value);
                let with = args.next().map(|a| boxed(a.value));
                ExprKind::Clone { expr, with }
            }
            // `clone(...)`, named arguments and spreads are ordinary calls
            // to the clone() function.
            args => ExprKind::Call {
                callee: boxed(self.keyword_name(clone_token)),
                args,
            },
        };
        Expr { kind, span }
    }

    /// At `(`: does the group look like an argument list rather than a
    /// parenthesized expression? See [`Self::clone_expr`].
    fn paren_group_is_arg_list(&self) -> bool {
        let first = self.peek_at(1);
        if first == T::Ellipsis {
            return true; // `(...)` or `(...$args)`
        }
        if (first == T::Identifier || first.is_keyword()) && self.peek_at(2) == T::Colon {
            return true; // named argument
        }
        let mut depth = 0usize;
        let mut i = 1;
        loop {
            match self.peek_at(i) {
                T::LParen | T::LBracket | T::LBrace => depth += 1,
                T::RParen | T::RBracket | T::RBrace => {
                    if depth == 0 {
                        return false;
                    }
                    depth -= 1;
                }
                T::Comma if depth == 0 => return true,
                T::Eof => return false,
                _ => {}
            }
            i += 1;
        }
    }

    fn new_expr(&mut self) -> Expr {
        let start = self.start();
        self.bump();
        if matches!(self.peek(), T::Class | T::AttributeStart)
            || (matches!(self.peek(), T::Readonly | T::Final | T::Abstract)
                && self.peek_at(1) == T::Class)
        {
            let (decl, args) = self.anonymous_class();
            let expr = Expr {
                kind: ExprKind::New {
                    class: NewClass::Anonymous(Box::new(decl)),
                    args,
                },
                span: self.span_from(start),
            };
            return self.postfix(expr, start);
        }

        let class_start = self.start();
        // PHP's `new_variable` grammar: a variable, or `Name::$prop`,
        // followed by `[...]`, `->prop` or `::$prop`, but no calls:
        // `new $obj->cls[0]`, `new static::$builder(...)`.
        let (base, chainable) = match self.peek() {
            T::Identifier
            | T::QualifiedName
            | T::FullyQualifiedName
            | T::RelativeName
            | T::Static => {
                let token = self.bump();
                let name = Expr {
                    kind: ExprKind::Name(self.name_from(token)),
                    span: token.span,
                };
                let static_prop =
                    self.at(T::DoubleColon) && matches!(self.peek_at(1), T::Variable | T::Dollar);
                (name, static_prop)
            }
            T::LParen => {
                self.bump();
                let expr = self.expr();
                self.expect(T::RParen, "')'");
                (expr, false)
            }
            T::Variable | T::Dollar => (self.primary(), true),
            _ => {
                self.error_expected("a class name after 'new'");
                return Expr {
                    kind: ExprKind::Error,
                    span: self.span_from(start),
                };
            }
        };
        let mut class = base;
        if chainable {
            loop {
                let kind = match self.peek() {
                    T::LBracket => {
                        self.bump();
                        let index = Some(boxed(self.expr()));
                        self.expect(T::RBracket, "']'");
                        ExprKind::ArrayDim {
                            array: boxed(class),
                            index,
                        }
                    }
                    T::Arrow | T::NullsafeArrow => {
                        let nullsafe = self.bump().kind == T::NullsafeArrow;
                        let property = self.member_name();
                        ExprKind::PropertyFetch {
                            object: boxed(class),
                            property,
                            nullsafe,
                        }
                    }
                    T::DoubleColon if matches!(self.peek_at(1), T::Variable | T::Dollar) => {
                        self.bump();
                        let property = boxed(self.primary());
                        ExprKind::StaticPropertyFetch {
                            class: boxed(class),
                            property,
                        }
                    }
                    _ => break,
                };
                class = Expr {
                    kind,
                    span: self.span_from(class_start),
                };
            }
        }
        let args = self.at(T::LParen).then(|| self.args());
        let has_args = args.is_some();
        let expr = Expr {
            kind: ExprKind::New {
                class: NewClass::Expr(boxed(class)),
                args,
            },
            span: self.span_from(start),
        };
        // PHP 8.4: `new Foo()->bar()` without wrapping parentheses, but only
        // when the arguments' parentheses are present.
        if has_args {
            self.postfix(expr, start)
        } else {
            expr
        }
    }

    /// Closures and arrow functions, with optional attributes and `static`.
    fn closure(&mut self) -> Expr {
        let start = self.start();
        let attributes = self.attributes();
        let is_static = self.eat(T::Static);
        let kind = if self.eat(T::Function) {
            let by_ref = self.eat(T::Amp);
            let params = self.params();
            let mut uses = Vec::new();
            if self.eat(T::Use) {
                self.expect(T::LParen, "'('");
                while !self.at(T::RParen) && !self.at(T::Eof) {
                    let by_ref = self.eat(T::Amp);
                    let name = self.variable_ident("a variable to capture");
                    uses.push(ClosureUse { name, by_ref });
                    if !self.eat(T::Comma) {
                        break;
                    }
                }
                self.expect(T::RParen, "')'");
            }
            let return_type = self.optional_return_type();
            let body = self.block();
            ExprKind::Closure(Box::new(Closure {
                attributes,
                is_static,
                by_ref,
                params,
                uses,
                return_type,
                body,
            }))
        } else if self.eat(T::Fn) {
            let by_ref = self.eat(T::Amp);
            let params = self.params();
            let return_type = self.optional_return_type();
            self.expect(T::DoubleArrow, "'=>'");
            let body = self.expr_bp(LOWEST);
            ExprKind::ArrowFn(Box::new(ArrowFn {
                attributes,
                is_static,
                by_ref,
                params,
                return_type,
                body,
            }))
        } else {
            self.error_expected("'function' or 'fn' after attributes");
            ExprKind::Error
        };
        let expr = Expr {
            kind,
            span: self.span_from(start),
        };
        self.postfix(expr, start)
    }
}

/// `08` or `0o19`: an octal literal with a digit 8 or 9.
fn is_invalid_octal(text: &[u8]) -> bool {
    let digits = match text {
        [b'0', b'o' | b'O', rest @ ..] => rest,
        [b'0', rest @ ..] if !rest.is_empty() && rest[0].is_ascii_digit() => rest,
        _ => return false,
    };
    digits.iter().any(|&b| b == b'8' || b == b'9')
}

/// Integer literal text to a value. Like PHP, a value too large for an
/// integer becomes a float.
fn parse_int(text: &[u8]) -> ExprKind {
    let clean: String = text
        .iter()
        .filter(|&&b| b != b'_')
        .map(|&b| b as char)
        .collect();
    let lower = clean.to_ascii_lowercase();
    let (digits, radix) = if let Some(hex) = lower.strip_prefix("0x") {
        (hex, 16)
    } else if let Some(bin) = lower.strip_prefix("0b") {
        (bin, 2)
    } else if let Some(oct) = lower.strip_prefix("0o") {
        (oct, 8)
    } else if lower.len() > 1 && lower.starts_with('0') {
        (&lower[1..], 8)
    } else {
        (lower.as_str(), 10)
    };
    match i64::from_str_radix(digits, radix) {
        Ok(v) => ExprKind::Int(v),
        // Overflow: the value becomes a float, computed exactly like PHP.
        // Decimal literals are correctly rounded (strtod). Hex accumulates
        // `value * 16 + digit`. Binary and octal compute
        // `value * radix + c - '0'` on the character code, which C evaluates
        // as `(value * radix + c) - 48` and which rounds differently.
        Err(_) if radix == 10 => ExprKind::Float(digits.parse().unwrap_or(f64::INFINITY)),
        Err(_) if radix == 16 => ExprKind::Float(
            digits
                .chars()
                .filter_map(|c| c.to_digit(16))
                .fold(0f64, |acc, d| acc * 16.0 + d as f64),
        ),
        Err(_) => ExprKind::Float(
            digits
                .bytes()
                .fold(0f64, |acc, c| (acc * radix as f64 + c as f64) - b'0' as f64),
        ),
    }
}

fn parse_float(text: &[u8]) -> f64 {
    let clean: String = text
        .iter()
        .filter(|&&b| b != b'_')
        .map(|&b| b as char)
        .collect();
    clean.parse().unwrap_or(0.0)
}

#[cfg(test)]
mod number_tests {
    use super::*;

    #[test]
    fn integers() {
        assert_eq!(parse_int(b"42"), ExprKind::Int(42));
        assert_eq!(parse_int(b"0x1F"), ExprKind::Int(31));
        assert_eq!(parse_int(b"0b1010"), ExprKind::Int(10));
        assert_eq!(parse_int(b"0o17"), ExprKind::Int(15));
        assert_eq!(parse_int(b"017"), ExprKind::Int(15));
        assert_eq!(parse_int(b"0"), ExprKind::Int(0));
        assert_eq!(parse_int(b"1_000_000"), ExprKind::Int(1_000_000));
        assert_eq!(parse_int(b"9223372036854775807"), ExprKind::Int(i64::MAX));
        assert_eq!(
            parse_int(b"9223372036854775808"),
            ExprKind::Float(9.223372036854776e18)
        );
        assert_eq!(
            parse_int(b"0xFFFFFFFFFFFFFFFF"),
            ExprKind::Float(1.8446744073709552e19)
        );
        // Values checked against PHP 8.4's var_dump().
        let ones = format!("0b{}", "1".repeat(64));
        assert_eq!(
            parse_int(ones.as_bytes()),
            ExprKind::Float(1.844674407370955e19)
        );
        assert_eq!(
            parse_int(b"0o1214177763170660743150"),
            ExprKind::Float(1.174989055067605e19)
        );
        assert_eq!(
            parse_int(b"01214177763170660743150"),
            ExprKind::Float(1.174989055067605e19)
        );
    }

    #[test]
    fn floats() {
        assert_eq!(parse_float(b"1.5"), 1.5);
        assert_eq!(parse_float(b".5"), 0.5);
        assert_eq!(parse_float(b"1."), 1.0);
        assert_eq!(parse_float(b"1e3"), 1000.0);
        assert_eq!(parse_float(b"1_000.5"), 1000.5);
    }
}
