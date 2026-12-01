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

use super::PhpParser;
use crate::php_token::{SourceSpan, TokenKind as T};
use crate::syntax_tree::*;

/// Operand binding powers. A level-`n` operator binds at `2n` (left side).
const BP_LOWEST: u8 = 0;
const BP_ASSIGN: u8 = 8;
/// Operand of `print` and `yield`: looser than assignment and ternary, but
/// stops at `and`/`or`/`xor`.
const PRINT_OPERAND: u8 = BP_ASSIGN;
/// Operand of `!`: takes `instanceof` and `**`.
const NOT_OPERAND: u8 = 38;
/// Operand of `-`, `+`, `~`, casts and `@`: takes only `**`.
const UNARY_OPERAND: u8 = 39;
/// Operand of `++`, `--`, `clone`: no binary operators at all.
const POSTFIX_ONLY: u8 = 100;

enum InfixKind {
    Binary(BinaryOp),
    Ternary,
    InstanceOf,
}

/// `(left binding power, right binding power, operator)`.
fn find_infix_binding(kind: T) -> Option<(u8, u8, InfixKind)> {
    use BinaryOp::*;
    let left = |level: u8| (level * 2, level * 2 + 1);
    let right = |level: u8| (level * 2 + 1, level * 2);
    let (bp, op) = match kind {
        T::Or => (left(1), InfixKind::Binary(LogicalOr)),
        T::Xor => (left(2), InfixKind::Binary(LogicalXor)),
        T::And => (left(3), InfixKind::Binary(LogicalAnd)),
        T::Question => (left(5), InfixKind::Ternary),
        T::QuestionQuestion => (right(6), InfixKind::Binary(Coalesce)),
        T::PipePipe => (left(7), InfixKind::Binary(Or)),
        T::AmpAmp => (left(8), InfixKind::Binary(And)),
        T::Pipe => (left(9), InfixKind::Binary(BitOr)),
        T::Caret => (left(10), InfixKind::Binary(BitXor)),
        T::Amp => (left(11), InfixKind::Binary(BitAnd)),
        T::EqEq => (left(12), InfixKind::Binary(Equal)),
        T::BangEq | T::LtGt => (left(12), InfixKind::Binary(NotEqual)),
        T::EqEqEq => (left(12), InfixKind::Binary(Identical)),
        T::BangEqEq => (left(12), InfixKind::Binary(NotIdentical)),
        T::Spaceship => (left(12), InfixKind::Binary(Spaceship)),
        T::Lt => (left(13), InfixKind::Binary(Less)),
        T::LtEq => (left(13), InfixKind::Binary(LessEqual)),
        T::Gt => (left(13), InfixKind::Binary(Greater)),
        T::GtEq => (left(13), InfixKind::Binary(GreaterEqual)),
        T::PipeGreater => (left(14), InfixKind::Binary(Pipe)),
        T::Dot => (left(15), InfixKind::Binary(Concat)),
        T::Shl => (left(16), InfixKind::Binary(Shl)),
        T::Shr => (left(16), InfixKind::Binary(Shr)),
        T::Plus => (left(17), InfixKind::Binary(Add)),
        T::Minus => (left(17), InfixKind::Binary(Sub)),
        T::Star => (left(18), InfixKind::Binary(Mul)),
        T::Slash => (left(18), InfixKind::Binary(Div)),
        T::Percent => (left(18), InfixKind::Binary(Mod)),
        T::InstanceOf => (left(19), InfixKind::InstanceOf),
        T::StarStar => (right(20), InfixKind::Binary(Pow)),
        _ => return None,
    };
    Some((bp.0, bp.1, op))
}

/// Comparison operators can't be chained: `1 < 2 < 3` is a syntax error.
fn find_non_associative_level(kind: T) -> Option<u8> {
    match kind {
        T::EqEq | T::BangEq | T::LtGt | T::EqEqEq | T::BangEqEq | T::Spaceship => Some(12),
        T::Lt | T::LtEq | T::Gt | T::GtEq => Some(13),
        _ => None,
    }
}

fn find_compound_assign_op(kind: T) -> Option<BinaryOp> {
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
    if find_infix_binding(kind).is_some() {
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
    ) && find_compound_assign_op(kind).is_none()
        && kind != T::Eq
}

fn is_assignable(expr: &ExprNode) -> bool {
    matches!(
        expr.expr_kind,
        ExprKind::Variable(_)
            | ExprKind::VariableVariable(_)
            | ExprKind::ArrayDim { .. }
            | ExprKind::PropertyFetch { .. }
            | ExprKind::StaticPropertyFetch { .. }
            | ExprKind::List(_)
            | ExprKind::Array { .. }
    )
}

fn box_expr(e: ExprNode) -> Box<ExprNode> {
    Box::new(e)
}

impl PhpParser<'_> {
    pub(super) fn parse_expr(&mut self) -> ExprNode {
        self.parse_expr_bp(BP_LOWEST)
    }

    pub(super) fn parse_expr_items(&mut self) -> Vec<ExprNode> {
        let mut exprs = vec![self.parse_expr()];
        while self.eat_kind(T::Comma) {
            exprs.push(self.parse_expr());
        }
        exprs
    }

    /// An expression, or nothing before `;`, `?>` or end of file.
    pub(super) fn parse_optional_expr(&mut self) -> Option<ExprNode> {
        (!matches!(self.peek_kind(), T::Semicolon | T::CloseTag | T::Eof))
            .then(|| self.parse_expr())
    }

    /// `( expr )`
    pub(super) fn parse_paren_expr(&mut self) -> ExprNode {
        self.expect_kind(T::LParen, "'('");
        let expr = self.parse_expr();
        self.expect_kind(T::RParen, "')'");
        expr
    }

    fn parse_expr_bp(&mut self, min_bp: u8) -> ExprNode {
        if !self.enter_nesting() {
            return ExprNode {
                expr_kind: ExprKind::Error,
                source_span: self.get_current_token().source_span,
            };
        }
        let expr = super::grow_stack(|| self.parse_expr_bp_inner(min_bp));
        self.leave_nesting();
        expr
    }

    fn parse_expr_bp_inner(&mut self, min_bp: u8) -> ExprNode {
        // These context flags apply to this expression only, not to the
        // expressions nested inside it.
        let bare_list_ok = std::mem::take(&mut self.bare_list_ok);
        let void_ok = std::mem::take(&mut self.void_ok);
        if self.is_at_kind(T::VoidCast) && !void_ok {
            let token = self.get_current_token();
            self.report_error(
                token.source_span,
                "syntax error: (void) can only be used as a statement",
            );
        }
        let start = self.get_start_offset();
        let mut lhs = self.parse_prefix();
        if let ExprKind::List(_) = lhs.expr_kind
            && !bare_list_ok
            && self.peek_kind() != T::Eq
        {
            self.report_error(
                lhs.source_span,
                "syntax error: list() must be assigned to: list(...) = $value",
            );
        }
        loop {
            let kind = self.peek_kind();

            // Assignment binds to the variable on its left regardless of
            // `min_bp`, matching PHP's grammar.
            if kind == T::Eq || find_compound_assign_op(kind).is_some() {
                if !is_assignable(&lhs) {
                    if matches!(lhs.expr_kind, ExprKind::Error) {
                        break;
                    }
                    let token = self.get_current_token();
                    self.report_error(
                        token.source_span,
                        "syntax error: cannot assign to this expression",
                    );
                }
                self.bump_token();
                let by_ref = kind == T::Eq && self.eat_kind(T::Amp);
                let value = box_expr(self.parse_expr_bp(BP_ASSIGN));
                let target = box_expr(lhs);
                let kind = match find_compound_assign_op(kind) {
                    Some(op) => ExprKind::CompoundAssign {
                        binary_op: op,
                        target_expr: target,
                        value_expr: value,
                    },
                    None if by_ref => ExprKind::AssignRef {
                        target_expr: target,
                        value_expr: value,
                    },
                    None => ExprKind::Assign {
                        target_expr: target,
                        value_expr: value,
                    },
                };
                lhs = ExprNode {
                    expr_kind: kind,
                    source_span: self.make_span_from(start),
                };
                continue;
            }

            let Some((l_bp, r_bp, op)) = find_infix_binding(kind) else {
                break;
            };
            if l_bp < min_bp {
                break;
            }
            let op_token = self.bump_token().token_kind;
            let kind = match op {
                InfixKind::Ternary => {
                    if self.eat_kind(T::Colon) {
                        let else_ = self.parse_expr_bp(r_bp);
                        ExprKind::Ternary {
                            condition_expr: box_expr(lhs),
                            then_expr: None,
                            else_expr: box_expr(else_),
                        }
                    } else {
                        let then = self.parse_expr_bp(BP_LOWEST);
                        self.expect_kind(T::Colon, "':' in the ternary operator");
                        let else_ = self.parse_expr_bp(r_bp);
                        if let ExprKind::Ternary { .. } = lhs.expr_kind
                            && !self.source_bytes[lhs.source_span.get_byte_range()]
                                .starts_with(b"(")
                        {
                            self.report_error(
                                self.make_span_from(start),
                                "unparenthesized nested ternary operators are not allowed; add parentheses",
                            );
                        }
                        ExprKind::Ternary {
                            condition_expr: box_expr(lhs),
                            then_expr: Some(box_expr(then)),
                            else_expr: box_expr(else_),
                        }
                    }
                }
                InfixKind::InstanceOf => {
                    let class = self.parse_expr_bp(r_bp);
                    ExprKind::InstanceOf {
                        operand_expr: box_expr(lhs),
                        class_expr: box_expr(class),
                    }
                }
                InfixKind::Binary(op) => {
                    let rhs = self.parse_expr_bp(r_bp);
                    ExprKind::Binary {
                        binary_op: op,
                        left_expr: box_expr(lhs),
                        right_expr: box_expr(rhs),
                    }
                }
            };
            lhs = ExprNode {
                expr_kind: kind,
                source_span: self.make_span_from(start),
            };

            if let Some(level) = find_non_associative_level(op_token)
                && find_non_associative_level(self.peek_kind()) == Some(level)
            {
                let token = self.get_current_token();
                self.report_error(token.source_span, "syntax error: comparison operators of the same kind cannot be chained; add parentheses");
            }
        }
        lhs
    }

    /// Prefix operators and keyword expressions, falling back to a primary
    /// expression with its postfix operators (`$a->b[0]()`).
    fn parse_prefix(&mut self) -> ExprNode {
        let start = self.get_start_offset();
        let token = self.get_current_token();
        let kind = match token.token_kind {
            T::Bang => self.parse_unary(UnaryOp::Not, NOT_OPERAND),
            T::Minus => self.parse_unary(UnaryOp::Neg, UNARY_OPERAND),
            T::Plus => self.parse_unary(UnaryOp::Plus, UNARY_OPERAND),
            T::Tilde => self.parse_unary(UnaryOp::BitNot, UNARY_OPERAND),
            T::At => self.parse_unary(UnaryOp::Silence, UNARY_OPERAND),
            T::VoidCast => {
                // `(void)` discards the whole expression after it.
                self.bump_token();
                ExprKind::Cast {
                    cast_kind: CastKind::Void,
                    operand_expr: box_expr(self.parse_expr_bp(BP_LOWEST)),
                }
            }
            T::IntCast
            | T::FloatCast
            | T::StringCast
            | T::BoolCast
            | T::ArrayCast
            | T::ObjectCast
            | T::UnsetCast => {
                self.bump_token();
                let kind = match token.token_kind {
                    T::IntCast => CastKind::Int,
                    T::FloatCast => CastKind::Float,
                    T::StringCast => CastKind::String,
                    T::BoolCast => CastKind::Bool,
                    T::ArrayCast => CastKind::Array,
                    T::ObjectCast => CastKind::Object,
                    _ => CastKind::Unset,
                };
                if kind == CastKind::Unset {
                    self.report_error(token.source_span, "the (unset) cast is no longer supported");
                }
                ExprKind::Cast {
                    cast_kind: kind,
                    operand_expr: box_expr(self.parse_expr_bp(UNARY_OPERAND)),
                }
            }
            T::PlusPlus | T::MinusMinus => {
                self.bump_token();
                let op = if token.token_kind == T::PlusPlus {
                    IncDecOp::PreInc
                } else {
                    IncDecOp::PreDec
                };
                ExprKind::IncDec {
                    inc_dec_op: op,
                    operand_expr: box_expr(self.parse_expr_bp(POSTFIX_ONLY)),
                }
            }
            T::Print => {
                self.bump_token();
                ExprKind::Print(box_expr(self.parse_expr_bp(PRINT_OPERAND)))
            }
            T::Yield => {
                self.bump_token();
                // `yield` has a value only if an expression follows:
                // `yield * -1` is `(yield) * -1`, but `yield -1` yields -1.
                if !can_start_expression(self.peek_kind()) {
                    ExprKind::Yield {
                        key_expr: None,
                        value_expr: None,
                    }
                } else {
                    let first = self.parse_expr_bp(PRINT_OPERAND);
                    if self.eat_kind(T::DoubleArrow) {
                        let value = self.parse_expr_bp(PRINT_OPERAND);
                        ExprKind::Yield {
                            key_expr: Some(box_expr(first)),
                            value_expr: Some(box_expr(value)),
                        }
                    } else {
                        ExprKind::Yield {
                            key_expr: None,
                            value_expr: Some(box_expr(first)),
                        }
                    }
                }
            }
            T::YieldFrom => {
                self.bump_token();
                ExprKind::YieldFrom(box_expr(self.parse_expr_bp(PRINT_OPERAND)))
            }
            T::Throw => {
                self.bump_token();
                ExprKind::Throw(box_expr(self.parse_expr_bp(BP_LOWEST)))
            }
            T::Include | T::IncludeOnce | T::Require | T::RequireOnce => {
                self.bump_token();
                let kind = match token.token_kind {
                    T::Include => IncludeKind::Include,
                    T::IncludeOnce => IncludeKind::IncludeOnce,
                    T::Require => IncludeKind::Require,
                    _ => IncludeKind::RequireOnce,
                };
                ExprKind::Include {
                    include_kind: kind,
                    path_expr: box_expr(self.parse_expr_bp(BP_LOWEST)),
                }
            }
            T::Clone => return self.parse_clone_expr(),
            T::New => return self.parse_new_expr(),
            T::Function | T::Fn | T::AttributeStart => return self.parse_closure(),
            T::Static if matches!(self.peek_kind_at(1), T::Function | T::Fn) => {
                return self.parse_closure();
            }
            T::Amp => {
                self.report_error(token.source_span, "syntax error: unexpected '&'");
                self.bump_token();
                return self.parse_prefix();
            }
            _ => {
                let primary = self.parse_primary();
                return self.parse_postfix(primary, start);
            }
        };
        ExprNode {
            expr_kind: kind,
            source_span: self.make_span_from(start),
        }
    }

    /// A keyword used as a function name, such as `exit` in `exit(...)`.
    fn make_keyword_name(&self, token: crate::php_token::PhpToken) -> ExprNode {
        let name = NameNode {
            name_kind: NameKind::Unqualified,
            name_text: ByteString::from(self.get_token_text(token)),
            source_span: token.source_span,
        };
        ExprNode {
            expr_kind: ExprKind::Name(name),
            source_span: token.source_span,
        }
    }

    /// `$a`, `$$a` or `${expr}` with nothing after it (for `global`).
    pub(super) fn parse_simple_variable(&mut self) -> ExprNode {
        self.parse_primary()
    }

    fn parse_unary(&mut self, op: UnaryOp, operand_bp: u8) -> ExprKind {
        self.bump_token();
        ExprKind::Unary {
            unary_op: op,
            operand_expr: box_expr(self.parse_expr_bp(operand_bp)),
        }
    }

    fn parse_primary(&mut self) -> ExprNode {
        let start = self.get_start_offset();
        let token = self.get_current_token();
        let kind = match token.token_kind {
            T::Variable => {
                self.bump_token();
                ExprKind::Variable(ByteString::from(&self.get_token_text(token)[1..]))
            }
            T::Dollar => {
                self.bump_token();
                if self.eat_kind(T::LBrace) {
                    let inner = self.parse_expr();
                    self.expect_kind(T::RBrace, "'}'");
                    ExprKind::VariableVariable(box_expr(inner))
                } else if matches!(self.peek_kind(), T::Variable | T::Dollar) {
                    ExprKind::VariableVariable(box_expr(self.parse_primary()))
                } else {
                    self.report_expected("a variable after '$'");
                    ExprKind::Error
                }
            }
            T::IntLiteral => {
                self.bump_token();
                let text = self.get_token_text(token);
                if is_invalid_octal(text) {
                    self.report_error(token.source_span, "syntax error: invalid numeric literal");
                }
                parse_int_literal(text)
            }
            T::FloatLiteral => {
                self.bump_token();
                ExprKind::Float(parse_float_literal(self.get_token_text(token)))
            }
            T::SingleQuotedString
            | T::DoubleQuotedString
            | T::Heredoc
            | T::Nowdoc
            | T::BacktickString => {
                self.bump_token();
                self.parse_string_literal(token)
            }
            T::Identifier | T::QualifiedName | T::FullyQualifiedName | T::RelativeName => {
                self.bump_token();
                ExprKind::Name(self.make_name_from(token))
            }
            T::Readonly if self.peek_kind_at(1) == T::LParen => {
                // A call to a function named `readonly`.
                self.bump_token();
                return self.make_keyword_name(token);
            }
            T::Static => {
                // `static::method()`, `new static`, `instanceof static`.
                self.bump_token();
                ExprKind::Name(self.make_name_from(token))
            }
            T::LParen => {
                self.bump_token();
                let inner = self.parse_expr();
                self.expect_kind(T::RParen, "')'");
                // Keep the parentheses in the span: it matters for checks
                // such as nested ternaries.
                return ExprNode {
                    expr_kind: inner.expr_kind,
                    source_span: self.make_span_from(start),
                };
            }
            T::LBracket => {
                self.bump_token();
                let items = self.parse_array_items(T::RBracket);
                ExprKind::Array {
                    array_items: items,
                    is_short: true,
                }
            }
            T::Array if self.peek_kind_at(1) == T::LParen => {
                self.bump_token();
                self.bump_token();
                let items = self.parse_array_items(T::RParen);
                ExprKind::Array {
                    array_items: items,
                    is_short: false,
                }
            }
            T::List => {
                self.bump_token();
                self.expect_kind(T::LParen, "'('");
                ExprKind::List(self.parse_array_items(T::RParen))
            }
            T::Isset => {
                self.bump_token();
                self.expect_kind(T::LParen, "'('");
                let mut exprs = Vec::new();
                while !self.is_at_kind(T::RParen) && !self.is_at_kind(T::Eof) {
                    exprs.push(self.parse_expr());
                    if !self.eat_kind(T::Comma) {
                        break;
                    }
                }
                self.expect_kind(T::RParen, "')'");
                ExprKind::Isset(exprs)
            }
            T::Empty => {
                self.bump_token();
                ExprKind::Empty(box_expr(self.parse_paren_expr()))
            }
            T::Eval => {
                self.bump_token();
                ExprKind::Eval(box_expr(self.parse_paren_expr()))
            }
            T::Exit => {
                self.bump_token();
                if !self.is_at_kind(T::LParen) {
                    ExprKind::Exit(None)
                } else {
                    // Since PHP 8.4 exit() is a real function: `exit(...)`,
                    // named arguments and spreads are all allowed.
                    match self.parse_arg_item_list() {
                        ArgItemList::List(args) if args.is_empty() => ExprKind::Exit(None),
                        ArgItemList::List(args)
                            if args.len() == 1
                                && args[0].arg_name.is_none()
                                && !args[0].is_spread =>
                        {
                            ExprKind::Exit(Some(box_expr(
                                args.into_iter().next().unwrap().value_expr,
                            )))
                        }
                        args => ExprKind::Call {
                            callee_expr: box_expr(self.make_keyword_name(token)),
                            arg_items: args,
                        },
                    }
                }
            }
            T::Match => self.parse_match_expr(),
            T::MagicClass
            | T::MagicDir
            | T::MagicFile
            | T::MagicFunction
            | T::MagicLine
            | T::MagicMethod
            | T::MagicNamespace
            | T::MagicProperty
            | T::MagicTrait => {
                self.bump_token();
                ExprKind::MagicConst(match token.token_kind {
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
                self.report_expected("an expression");
                ExprKind::Error
            }
        };
        ExprNode {
            expr_kind: kind,
            source_span: self.make_span_from(start),
        }
    }

    /// `[i]`, `->x`, `?->x`, `::x`, `(args)`, `++`, `--` after a primary.
    fn parse_postfix(&mut self, mut expr: ExprNode, start: u32) -> ExprNode {
        if matches!(expr.expr_kind, ExprKind::Error) {
            return expr;
        }
        loop {
            let kind = match self.peek_kind() {
                T::LBracket => {
                    self.bump_token();
                    let index =
                        (!self.is_at_kind(T::RBracket)).then(|| box_expr(self.parse_expr()));
                    self.expect_kind(T::RBracket, "']'");
                    ExprKind::ArrayDim {
                        array_expr: box_expr(expr),
                        index_expr: index,
                    }
                }
                T::Arrow | T::NullsafeArrow => {
                    let nullsafe = self.bump_token().token_kind == T::NullsafeArrow;
                    let member = self.parse_member_name();
                    if self.is_at_kind(T::LParen) {
                        let args = self.parse_arg_item_list();
                        ExprKind::MethodCall {
                            object_expr: box_expr(expr),
                            method_name: member,
                            arg_items: args,
                            is_nullsafe: nullsafe,
                        }
                    } else {
                        ExprKind::PropertyFetch {
                            object_expr: box_expr(expr),
                            property_name: member,
                            is_nullsafe: nullsafe,
                        }
                    }
                }
                T::DoubleColon => {
                    self.bump_token();
                    self.parse_static_member(expr)
                }
                T::LParen => {
                    let args = self.parse_arg_item_list();
                    ExprKind::Call {
                        callee_expr: box_expr(expr),
                        arg_items: args,
                    }
                }
                T::PlusPlus | T::MinusMinus => {
                    let op = if self.bump_token().token_kind == T::PlusPlus {
                        IncDecOp::PostInc
                    } else {
                        IncDecOp::PostDec
                    };
                    let kind = ExprKind::IncDec {
                        inc_dec_op: op,
                        operand_expr: box_expr(expr),
                    };
                    return ExprNode {
                        expr_kind: kind,
                        source_span: self.make_span_from(start),
                    };
                }
                _ => return expr,
            };
            expr = ExprNode {
                expr_kind: kind,
                source_span: self.make_span_from(start),
            };
        }
    }

    /// After `Foo::`: a constant, `class`, a static property or a static call.
    fn parse_static_member(&mut self, class: ExprNode) -> ExprKind {
        let class = box_expr(class);
        match self.peek_kind() {
            T::Variable | T::Dollar => {
                let var = self.parse_primary();
                if self.is_at_kind(T::LParen) {
                    // `Foo::$method()` calls the method named by `$method`.
                    let args = self.parse_arg_item_list();
                    ExprKind::StaticCall {
                        class_expr: class,
                        method_name: MemberName::Expr(box_expr(var)),
                        arg_items: args,
                    }
                } else {
                    ExprKind::StaticPropertyFetch {
                        class_expr: class,
                        property_expr: box_expr(var),
                    }
                }
            }
            T::LBrace => {
                self.bump_token();
                let name = MemberName::Expr(box_expr(self.parse_expr()));
                self.expect_kind(T::RBrace, "'}'");
                if self.is_at_kind(T::LParen) {
                    let args = self.parse_arg_item_list();
                    ExprKind::StaticCall {
                        class_expr: class,
                        method_name: name,
                        arg_items: args,
                    }
                } else {
                    ExprKind::ClassConstFetch {
                        class_expr: class,
                        const_name: name,
                    }
                }
            }
            _ => {
                let name =
                    MemberName::Ident(self.parse_ident_or_keyword("a member name after '::'"));
                if self.is_at_kind(T::LParen) {
                    let args = self.parse_arg_item_list();
                    ExprKind::StaticCall {
                        class_expr: class,
                        method_name: name,
                        arg_items: args,
                    }
                } else {
                    ExprKind::ClassConstFetch {
                        class_expr: class,
                        const_name: name,
                    }
                }
            }
        }
    }

    /// The name after `->` or `?->`.
    fn parse_member_name(&mut self) -> MemberName {
        match self.peek_kind() {
            T::Identifier => {
                let token = self.bump_token();
                MemberName::Ident(self.make_ident_from(token))
            }
            T::Variable | T::Dollar => MemberName::Expr(box_expr(self.parse_primary())),
            T::LBrace => {
                self.bump_token();
                let expr = self.parse_expr();
                self.expect_kind(T::RBrace, "'}'");
                MemberName::Expr(box_expr(expr))
            }
            _ => {
                let ident = self.parse_ident_or_keyword("a property or method name");
                MemberName::Ident(ident)
            }
        }
    }

    /// `(args)`, or `(...)` for a first-class callable.
    pub(super) fn parse_arg_item_list(&mut self) -> ArgItemList {
        self.expect_kind(T::LParen, "'('");
        if self.is_at_kind(T::Ellipsis) && self.peek_kind_at(1) == T::RParen {
            self.bump_token();
            self.bump_token();
            return ArgItemList::FirstClassCallable;
        }
        let mut args = Vec::new();
        while !self.is_at_kind(T::RParen) && !self.is_at_kind(T::Eof) {
            let start = self.get_start_offset();
            let spread = self.eat_kind(T::Ellipsis);
            let name = (!spread
                && (self.is_at_kind(T::Identifier) || self.peek_kind().is_keyword())
                && self.peek_kind_at(1) == T::Colon)
                .then(|| {
                    let name = self.parse_ident_or_keyword("an argument name");
                    self.bump_token();
                    name
                });
            let value = self.parse_expr();
            let is_error = matches!(value.expr_kind, ExprKind::Error);
            args.push(ArgNode {
                arg_name: name,
                value_expr: value,
                is_spread: spread,
                source_span: self.make_span_from(start),
            });
            if is_error || !self.eat_kind(T::Comma) {
                break;
            }
        }
        if !self.expect_kind(T::RParen, "')' to end the argument list") {
            self.skip_to_closing(T::LParen, T::RParen);
        }
        ArgItemList::List(args)
    }

    /// Error recovery inside a bracketed list: skip to the closing token at
    /// this nesting level, without passing a `;` or `{`.
    fn skip_to_closing(&mut self, open: T, close: T) {
        let mut depth = 0;
        loop {
            let kind = self.peek_kind();
            if kind == T::Eof || kind == T::Semicolon || kind == T::LBrace {
                return;
            }
            self.bump_token();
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
    fn parse_array_items(&mut self, close: T) -> Vec<Option<ArrayItem>> {
        let mut items = Vec::new();
        loop {
            if self.is_at_kind(close) || self.is_at_kind(T::Eof) {
                break;
            }
            if self.eat_kind(T::Comma) {
                // A skipped slot, as in `[, $second] = $pair`.
                items.push(None);
                continue;
            }
            let start = self.get_start_offset();
            let item = if self.eat_kind(T::Ellipsis) {
                ArrayItem {
                    key_expr: None,
                    value_expr: self.parse_expr(),
                    by_ref: false,
                    is_spread: true,
                    source_span: SourceSpan::default(),
                }
            } else {
                let by_ref = self.eat_kind(T::Amp);
                // Items may be nested destructuring: `list($a, list($b))`.
                self.bare_list_ok = true;
                let first = self.parse_expr();
                if !by_ref && self.eat_kind(T::DoubleArrow) {
                    let by_ref = self.eat_kind(T::Amp);
                    self.bare_list_ok = true;
                    let value = self.parse_expr();
                    ArrayItem {
                        key_expr: Some(first),
                        value_expr: value,
                        by_ref,
                        is_spread: false,
                        source_span: SourceSpan::default(),
                    }
                } else {
                    ArrayItem {
                        key_expr: None,
                        value_expr: first,
                        by_ref,
                        is_spread: false,
                        source_span: SourceSpan::default(),
                    }
                }
            };
            let is_error = matches!(item.value_expr.expr_kind, ExprKind::Error);
            items.push(Some(ArrayItem {
                source_span: self.make_span_from(start),
                ..item
            }));
            if is_error || !self.eat_kind(T::Comma) {
                break;
            }
        }
        if !self.expect_kind(close, if close == T::RBracket { "']'" } else { "')'" }) {
            let open = if close == T::RBracket {
                T::LBracket
            } else {
                T::LParen
            };
            self.skip_to_closing(open, close);
        }
        items
    }

    fn parse_match_expr(&mut self) -> ExprKind {
        self.bump_token();
        let subject = box_expr(self.parse_paren_expr());
        let mut arms = Vec::new();
        self.expect_kind(T::LBrace, "'{'");
        while !self.is_at_kind(T::RBrace) && !self.is_at_kind(T::Eof) {
            let start = self.get_start_offset();
            let conds = if self.is_at_kind(T::Default)
                && matches!(self.peek_kind_at(1), T::DoubleArrow | T::Comma)
            {
                self.bump_token();
                self.eat_kind(T::Comma);
                None
            } else {
                let mut conds = Vec::new();
                loop {
                    conds.push(self.parse_expr());
                    if !self.eat_kind(T::Comma) || self.is_at_kind(T::DoubleArrow) {
                        break;
                    }
                }
                Some(conds)
            };
            if !self.expect_kind(T::DoubleArrow, "'=>'") {
                self.skip_to_closing(T::LBrace, T::RBrace);
                return ExprKind::Match {
                    subject_expr: subject,
                    arm_items: arms,
                };
            }
            let body = self.parse_expr();
            arms.push(MatchArm {
                condition_items: conds,
                body_expr: body,
                source_span: self.make_span_from(start),
            });
            if !self.eat_kind(T::Comma) {
                break;
            }
        }
        self.expect_kind(T::RBrace, "'}'");
        ExprKind::Match {
            subject_expr: subject,
            arm_items: arms,
        }
    }

    /// `clone $x`, or PHP 8.5 `clone($x, ['prop' => $value])`.
    ///
    /// Parentheses after `clone` usually belong to the operand:
    /// `clone ($a)->b` clones `($a)->b`. They form PHP 8.5's function-call
    /// syntax only when they are clearly an argument list: a top-level comma
    /// (even trailing), `...`, or a named argument. That form can't be
    /// followed by `->` or `[`.
    fn parse_clone_expr(&mut self) -> ExprNode {
        let start = self.get_start_offset();
        let clone_token = self.bump_token();
        if !(self.is_at_kind(T::LParen) && self.is_paren_group_arg_list()) {
            let expr = box_expr(self.parse_expr_bp(POSTFIX_ONLY));
            return ExprNode {
                expr_kind: ExprKind::Clone {
                    operand_expr: expr,
                    with_expr: None,
                },
                source_span: self.make_span_from(start),
            };
        }
        let args = self.parse_arg_item_list();
        let span = self.make_span_from(start);
        let simple = matches!(&args, ArgItemList::List(list)
            if !list.is_empty() && list.len() <= 2 && list.iter().all(|a| a.arg_name.is_none() && !a.is_spread));
        let kind = match args {
            ArgItemList::List(args) if simple => {
                let mut args = args.into_iter();
                let expr = box_expr(args.next().unwrap().value_expr);
                let with = args.next().map(|a| box_expr(a.value_expr));
                ExprKind::Clone {
                    operand_expr: expr,
                    with_expr: with,
                }
            }
            // `clone(...)`, named arguments and spreads are ordinary calls
            // to the clone() function.
            args => ExprKind::Call {
                callee_expr: box_expr(self.make_keyword_name(clone_token)),
                arg_items: args,
            },
        };
        ExprNode {
            expr_kind: kind,
            source_span: span,
        }
    }

    /// At `(`: does the group look like an argument list rather than a
    /// parenthesized expression? See [`Self::clone_expr`].
    fn is_paren_group_arg_list(&self) -> bool {
        let first = self.peek_kind_at(1);
        if first == T::Ellipsis {
            return true; // `(...)` or `(...$args)`
        }
        if (first == T::Identifier || first.is_keyword()) && self.peek_kind_at(2) == T::Colon {
            return true; // named argument
        }
        let mut depth = 0usize;
        let mut i = 1;
        loop {
            match self.peek_kind_at(i) {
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

    fn parse_new_expr(&mut self) -> ExprNode {
        let start = self.get_start_offset();
        self.bump_token();
        if matches!(self.peek_kind(), T::Class | T::AttributeStart)
            || (matches!(self.peek_kind(), T::Readonly | T::Final | T::Abstract)
                && self.peek_kind_at(1) == T::Class)
        {
            let (decl, args) = self.parse_anonymous_class();
            let expr = ExprNode {
                expr_kind: ExprKind::New {
                    new_class: NewClass::Anonymous(Box::new(decl)),
                    arg_items: args,
                },
                source_span: self.make_span_from(start),
            };
            return self.parse_postfix(expr, start);
        }

        let class_start = self.get_start_offset();
        // PHP's `new_variable` grammar: a variable, or `Name::$prop`,
        // followed by `[...]`, `->prop` or `::$prop`, but no calls:
        // `new $obj->cls[0]`, `new static::$builder(...)`.
        let (base, chainable) = match self.peek_kind() {
            T::Identifier
            | T::QualifiedName
            | T::FullyQualifiedName
            | T::RelativeName
            | T::Static => {
                let token = self.bump_token();
                let name = ExprNode {
                    expr_kind: ExprKind::Name(self.make_name_from(token)),
                    source_span: token.source_span,
                };
                let static_prop = self.is_at_kind(T::DoubleColon)
                    && matches!(self.peek_kind_at(1), T::Variable | T::Dollar);
                (name, static_prop)
            }
            T::LParen => {
                self.bump_token();
                let expr = self.parse_expr();
                self.expect_kind(T::RParen, "')'");
                (expr, false)
            }
            T::Variable | T::Dollar => (self.parse_primary(), true),
            _ => {
                self.report_expected("a class name after 'new'");
                return ExprNode {
                    expr_kind: ExprKind::Error,
                    source_span: self.make_span_from(start),
                };
            }
        };
        let mut class = base;
        if chainable {
            loop {
                let kind = match self.peek_kind() {
                    T::LBracket => {
                        self.bump_token();
                        let index = Some(box_expr(self.parse_expr()));
                        self.expect_kind(T::RBracket, "']'");
                        ExprKind::ArrayDim {
                            array_expr: box_expr(class),
                            index_expr: index,
                        }
                    }
                    T::Arrow | T::NullsafeArrow => {
                        let nullsafe = self.bump_token().token_kind == T::NullsafeArrow;
                        let property = self.parse_member_name();
                        ExprKind::PropertyFetch {
                            object_expr: box_expr(class),
                            property_name: property,
                            is_nullsafe: nullsafe,
                        }
                    }
                    T::DoubleColon if matches!(self.peek_kind_at(1), T::Variable | T::Dollar) => {
                        self.bump_token();
                        let property = box_expr(self.parse_primary());
                        ExprKind::StaticPropertyFetch {
                            class_expr: box_expr(class),
                            property_expr: property,
                        }
                    }
                    _ => break,
                };
                class = ExprNode {
                    expr_kind: kind,
                    source_span: self.make_span_from(class_start),
                };
            }
        }
        let args = self
            .is_at_kind(T::LParen)
            .then(|| self.parse_arg_item_list());
        let has_args = args.is_some();
        let expr = ExprNode {
            expr_kind: ExprKind::New {
                new_class: NewClass::Expr(box_expr(class)),
                arg_items: args,
            },
            source_span: self.make_span_from(start),
        };
        // PHP 8.4: `new Foo()->bar()` without wrapping parentheses, but only
        // when the arguments' parentheses are present.
        if has_args {
            self.parse_postfix(expr, start)
        } else {
            expr
        }
    }

    /// Closures and arrow functions, with optional attributes and `static`.
    fn parse_closure(&mut self) -> ExprNode {
        let start = self.get_start_offset();
        let attributes = self.parse_attribute_items();
        let is_static = self.eat_kind(T::Static);
        let kind = if self.eat_kind(T::Function) {
            let by_ref = self.eat_kind(T::Amp);
            let params = self.parse_param_items();
            let mut uses = Vec::new();
            if self.eat_kind(T::Use) {
                self.expect_kind(T::LParen, "'('");
                while !self.is_at_kind(T::RParen) && !self.is_at_kind(T::Eof) {
                    let by_ref = self.eat_kind(T::Amp);
                    let name = self.parse_variable_ident("a variable to capture");
                    uses.push(ClosureUse {
                        var_name: name,
                        by_ref,
                    });
                    if !self.eat_kind(T::Comma) {
                        break;
                    }
                }
                self.expect_kind(T::RParen, "')'");
            }
            let return_type = self.parse_optional_return_type();
            let body = self.parse_block();
            ExprKind::Closure(Box::new(ClosureNode {
                attribute_items: attributes,
                is_static,
                by_ref,
                param_items: params,
                use_items: uses,
                return_type,
                body_items: body,
            }))
        } else if self.eat_kind(T::Fn) {
            let by_ref = self.eat_kind(T::Amp);
            let params = self.parse_param_items();
            let return_type = self.parse_optional_return_type();
            self.expect_kind(T::DoubleArrow, "'=>'");
            let body = self.parse_expr_bp(BP_LOWEST);
            ExprKind::ArrowFn(Box::new(ArrowFn {
                attribute_items: attributes,
                is_static,
                by_ref,
                param_items: params,
                return_type,
                body_expr: body,
            }))
        } else {
            self.report_expected("'function' or 'fn' after attributes");
            ExprKind::Error
        };
        let expr = ExprNode {
            expr_kind: kind,
            source_span: self.make_span_from(start),
        };
        self.parse_postfix(expr, start)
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
fn parse_int_literal(text: &[u8]) -> ExprKind {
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

fn parse_float_literal(text: &[u8]) -> f64 {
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
        assert_eq!(parse_int_literal(b"42"), ExprKind::Int(42));
        assert_eq!(parse_int_literal(b"0x1F"), ExprKind::Int(31));
        assert_eq!(parse_int_literal(b"0b1010"), ExprKind::Int(10));
        assert_eq!(parse_int_literal(b"0o17"), ExprKind::Int(15));
        assert_eq!(parse_int_literal(b"017"), ExprKind::Int(15));
        assert_eq!(parse_int_literal(b"0"), ExprKind::Int(0));
        assert_eq!(parse_int_literal(b"1_000_000"), ExprKind::Int(1_000_000));
        assert_eq!(
            parse_int_literal(b"9223372036854775807"),
            ExprKind::Int(i64::MAX)
        );
        assert_eq!(
            parse_int_literal(b"9223372036854775808"),
            ExprKind::Float(9.223372036854776e18)
        );
        assert_eq!(
            parse_int_literal(b"0xFFFFFFFFFFFFFFFF"),
            ExprKind::Float(1.8446744073709552e19)
        );
        // Values checked against PHP 8.4's var_dump().
        let ones = format!("0b{}", "1".repeat(64));
        assert_eq!(
            parse_int_literal(ones.as_bytes()),
            ExprKind::Float(1.844674407370955e19)
        );
        assert_eq!(
            parse_int_literal(b"0o1214177763170660743150"),
            ExprKind::Float(1.174989055067605e19)
        );
        assert_eq!(
            parse_int_literal(b"01214177763170660743150"),
            ExprKind::Float(1.174989055067605e19)
        );
    }

    #[test]
    fn floats() {
        assert_eq!(parse_float_literal(b"1.5"), 1.5);
        assert_eq!(parse_float_literal(b".5"), 0.5);
        assert_eq!(parse_float_literal(b"1."), 1.0);
        assert_eq!(parse_float_literal(b"1e3"), 1000.0);
        assert_eq!(parse_float_literal(b"1_000.5"), 1000.5);
    }
}
