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
use crate::php_token::{SourceSpan, TokenKind};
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
fn find_infix_binding(token_kind: TokenKind) -> Option<(u8, u8, InfixKind)> {
    use BinaryOp::*;
    let left_assoc = |op_level: u8| (op_level * 2, op_level * 2 + 1);
    let right_assoc = |op_level: u8| (op_level * 2 + 1, op_level * 2);
    let (binding_pair, infix_kind) = match token_kind {
        TokenKind::Or => (left_assoc(1), InfixKind::Binary(LogicalOr)),
        TokenKind::Xor => (left_assoc(2), InfixKind::Binary(LogicalXor)),
        TokenKind::And => (left_assoc(3), InfixKind::Binary(LogicalAnd)),
        TokenKind::Question => (left_assoc(5), InfixKind::Ternary),
        TokenKind::QuestionQuestion => (right_assoc(6), InfixKind::Binary(Coalesce)),
        TokenKind::PipePipe => (left_assoc(7), InfixKind::Binary(Or)),
        TokenKind::AmpAmp => (left_assoc(8), InfixKind::Binary(And)),
        TokenKind::Pipe => (left_assoc(9), InfixKind::Binary(BitOr)),
        TokenKind::Caret => (left_assoc(10), InfixKind::Binary(BitXor)),
        TokenKind::Amp => (left_assoc(11), InfixKind::Binary(BitAnd)),
        TokenKind::EqEq => (left_assoc(12), InfixKind::Binary(Equal)),
        TokenKind::BangEq | TokenKind::LtGt => (left_assoc(12), InfixKind::Binary(NotEqual)),
        TokenKind::EqEqEq => (left_assoc(12), InfixKind::Binary(Identical)),
        TokenKind::BangEqEq => (left_assoc(12), InfixKind::Binary(NotIdentical)),
        TokenKind::Spaceship => (left_assoc(12), InfixKind::Binary(Spaceship)),
        TokenKind::Lt => (left_assoc(13), InfixKind::Binary(Less)),
        TokenKind::LtEq => (left_assoc(13), InfixKind::Binary(LessEqual)),
        TokenKind::Gt => (left_assoc(13), InfixKind::Binary(Greater)),
        TokenKind::GtEq => (left_assoc(13), InfixKind::Binary(GreaterEqual)),
        TokenKind::PipeGreater => (left_assoc(14), InfixKind::Binary(Pipe)),
        TokenKind::Dot => (left_assoc(15), InfixKind::Binary(Concat)),
        TokenKind::Shl => (left_assoc(16), InfixKind::Binary(Shl)),
        TokenKind::Shr => (left_assoc(16), InfixKind::Binary(Shr)),
        TokenKind::Plus => (left_assoc(17), InfixKind::Binary(Add)),
        TokenKind::Minus => (left_assoc(17), InfixKind::Binary(Sub)),
        TokenKind::Star => (left_assoc(18), InfixKind::Binary(Mul)),
        TokenKind::Slash => (left_assoc(18), InfixKind::Binary(Div)),
        TokenKind::Percent => (left_assoc(18), InfixKind::Binary(Mod)),
        TokenKind::InstanceOf => (left_assoc(19), InfixKind::InstanceOf),
        TokenKind::StarStar => (right_assoc(20), InfixKind::Binary(Pow)),
        _ => return None,
    };
    Some((binding_pair.0, binding_pair.1, infix_kind))
}

/// Comparison operators can't be chained: `1 < 2 < 3` is a syntax error.
fn find_non_associative_level(token_kind: TokenKind) -> Option<u8> {
    match token_kind {
        TokenKind::EqEq
        | TokenKind::BangEq
        | TokenKind::LtGt
        | TokenKind::EqEqEq
        | TokenKind::BangEqEq
        | TokenKind::Spaceship => Some(12),
        TokenKind::Lt | TokenKind::LtEq | TokenKind::Gt | TokenKind::GtEq => Some(13),
        _ => None,
    }
}

fn find_compound_assign_op(token_kind: TokenKind) -> Option<BinaryOp> {
    use BinaryOp::*;
    Some(match token_kind {
        TokenKind::PlusEq => Add,
        TokenKind::MinusEq => Sub,
        TokenKind::StarEq => Mul,
        TokenKind::SlashEq => Div,
        TokenKind::PercentEq => Mod,
        TokenKind::StarStarEq => Pow,
        TokenKind::DotEq => Concat,
        TokenKind::ShlEq => Shl,
        TokenKind::ShrEq => Shr,
        TokenKind::AmpEq => BitAnd,
        TokenKind::PipeEq => BitOr,
        TokenKind::CaretEq => BitXor,
        TokenKind::QuestionQuestionEq => Coalesce,
        _ => return None,
    })
}

/// Whether a token can begin an expression.
fn can_start_expression(token_kind: TokenKind) -> bool {
    if find_infix_binding(token_kind).is_some() {
        // Of the binary operators, only these are also prefix operators.
        return matches!(
            token_kind,
            TokenKind::Plus | TokenKind::Minus | TokenKind::Amp
        );
    }
    !matches!(
        token_kind,
        TokenKind::Semicolon
            | TokenKind::Comma
            | TokenKind::RParen
            | TokenKind::RBracket
            | TokenKind::RBrace
            | TokenKind::Colon
            | TokenKind::DoubleArrow
            | TokenKind::As
            | TokenKind::CloseTag
            | TokenKind::Eof
    ) && find_compound_assign_op(token_kind).is_none()
        && token_kind != TokenKind::Eq
}

fn is_assignable(checked_expr: &ExprNode) -> bool {
    matches!(
        checked_expr.expr_kind,
        ExprKind::Variable(_)
            | ExprKind::VariableVariable(_)
            | ExprKind::ArrayDim { .. }
            | ExprKind::PropertyFetch { .. }
            | ExprKind::StaticPropertyFetch { .. }
            | ExprKind::List(_)
            | ExprKind::Array { .. }
    )
}

fn box_expr(expr_node: ExprNode) -> Box<ExprNode> {
    Box::new(expr_node)
}

impl PhpParser<'_> {
    pub(super) fn parse_expr(&mut self) -> ExprNode {
        self.parse_expr_bp(BP_LOWEST)
    }

    pub(super) fn parse_expr_items(&mut self) -> Vec<ExprNode> {
        let mut expr_items = vec![self.parse_expr()];
        while self.eat_kind(TokenKind::Comma) {
            expr_items.push(self.parse_expr());
        }
        expr_items
    }

    /// An expression, or nothing before `;`, `?>` or end of file.
    pub(super) fn parse_optional_expr(&mut self) -> Option<ExprNode> {
        (!matches!(
            self.peek_kind(),
            TokenKind::Semicolon | TokenKind::CloseTag | TokenKind::Eof
        ))
        .then(|| self.parse_expr())
    }

    /// `( expr )`
    pub(super) fn parse_paren_expr(&mut self) -> ExprNode {
        self.expect_kind(TokenKind::LParen, "'('");
        let inner_expr = self.parse_expr();
        self.expect_kind(TokenKind::RParen, "')'");
        inner_expr
    }

    /// `$a`, `$$a` or `${expr}` with nothing after it (for `global`).
    pub(super) fn parse_simple_variable(&mut self) -> ExprNode {
        self.parse_primary()
    }

    /// `(args)`, or `(...)` for a first-class callable.
    pub(super) fn parse_arg_item_list(&mut self) -> ArgItemList {
        self.expect_kind(TokenKind::LParen, "'('");
        if self.is_at_kind(TokenKind::Ellipsis) && self.peek_kind_at(1) == TokenKind::RParen {
            self.bump_token();
            self.bump_token();
            return ArgItemList::FirstClassCallable;
        }
        let mut arg_items = Vec::new();
        while !self.is_at_kind(TokenKind::RParen) && !self.is_at_kind(TokenKind::Eof) {
            let start_offset = self.get_start_offset();
            let is_spread = self.eat_kind(TokenKind::Ellipsis);
            let arg_name = (!is_spread
                && (self.is_at_kind(TokenKind::Identifier) || self.peek_kind().is_keyword())
                && self.peek_kind_at(1) == TokenKind::Colon)
                .then(|| {
                    let parsed_name = self.parse_ident_or_keyword("an argument name");
                    self.bump_token();
                    parsed_name
                });
            let value_expr = self.parse_expr();
            let is_error = matches!(value_expr.expr_kind, ExprKind::Error);
            arg_items.push(ArgNode {
                arg_name,
                value_expr,
                is_spread,
                source_span: self.make_span_from(start_offset),
            });
            if is_error || !self.eat_kind(TokenKind::Comma) {
                break;
            }
        }
        if !self.expect_kind(TokenKind::RParen, "')' to end the argument list") {
            self.skip_to_closing(TokenKind::LParen, TokenKind::RParen);
        }
        ArgItemList::List(arg_items)
    }

    fn parse_expr_bp(&mut self, min_binding_power: u8) -> ExprNode {
        if !self.enter_nesting() {
            return ExprNode {
                expr_kind: ExprKind::Error,
                source_span: self.get_current_token().source_span,
            };
        }
        let parsed_expr = super::grow_stack(|| self.parse_expr_bp_inner(min_binding_power));
        self.leave_nesting();
        parsed_expr
    }

    fn parse_expr_bp_inner(&mut self, min_binding_power: u8) -> ExprNode {
        // These context flags apply to this expression only, not to the
        // expressions nested inside it.
        let bare_list_ok = std::mem::take(&mut self.bare_list_ok);
        let void_ok = std::mem::take(&mut self.void_ok);
        if self.is_at_kind(TokenKind::VoidCast) && !void_ok {
            let current_token = self.get_current_token();
            self.report_error(
                current_token.source_span,
                "syntax error: (void) can only be used as a statement",
            );
        }
        let start_offset = self.get_start_offset();
        let mut left_expr = self.parse_prefix();
        if let ExprKind::List(_) = left_expr.expr_kind
            && !bare_list_ok
            && self.peek_kind() != TokenKind::Eq
        {
            self.report_error(
                left_expr.source_span,
                "syntax error: list() must be assigned to: list(...) = $value",
            );
        }
        loop {
            let next_kind = self.peek_kind();

            // Assignment binds to the variable on its left regardless of
            // `min_binding_power`, matching PHP's grammar.
            if next_kind == TokenKind::Eq || find_compound_assign_op(next_kind).is_some() {
                if !is_assignable(&left_expr) {
                    if matches!(left_expr.expr_kind, ExprKind::Error) {
                        break;
                    }
                    // PHP's grammar takes a call here; its compiler rejects it.
                    let mut root_expr = &left_expr;
                    while let ExprKind::ArrayDim { array_expr, .. } = &root_expr.expr_kind {
                        root_expr = array_expr;
                    }
                    let call_word = match &root_expr.expr_kind {
                        ExprKind::Call { .. } => Some("function"),
                        ExprKind::MethodCall { .. } | ExprKind::StaticCall { .. } => Some("method"),
                        _ => None,
                    };
                    let current_token = self.get_current_token();
                    match call_word {
                        Some(call_word) => self.report_late_compile_error(
                            left_expr.source_span,
                            format!("Can't use {call_word} return value in write context"),
                        ),
                        None => self.report_error(
                            current_token.source_span,
                            "syntax error: cannot assign to this expression",
                        ),
                    }
                }
                self.bump_token();
                let by_ref = next_kind == TokenKind::Eq && self.eat_kind(TokenKind::Amp);
                let value_expr = box_expr(self.parse_expr_bp(BP_ASSIGN));
                let target_expr = box_expr(left_expr);
                let assign_kind = match find_compound_assign_op(next_kind) {
                    Some(binary_op) => ExprKind::CompoundAssign {
                        binary_op,
                        target_expr,
                        value_expr,
                    },
                    None if by_ref => ExprKind::AssignRef {
                        target_expr,
                        value_expr,
                    },
                    None => ExprKind::Assign {
                        target_expr,
                        value_expr,
                    },
                };
                left_expr = ExprNode {
                    expr_kind: assign_kind,
                    source_span: self.make_span_from(start_offset),
                };
                continue;
            }

            let Some((left_power, right_power, infix_kind)) = find_infix_binding(next_kind) else {
                break;
            };
            if left_power < min_binding_power {
                break;
            }
            let operator_kind = self.bump_token().token_kind;
            let infix_expr_kind = match infix_kind {
                InfixKind::Ternary => {
                    if self.eat_kind(TokenKind::Colon) {
                        let else_expr = self.parse_expr_bp(right_power);
                        ExprKind::Ternary {
                            condition_expr: box_expr(left_expr),
                            then_expr: None,
                            else_expr: box_expr(else_expr),
                        }
                    } else {
                        let then_expr = self.parse_expr_bp(BP_LOWEST);
                        self.expect_kind(TokenKind::Colon, "':' in the ternary operator");
                        let else_expr = self.parse_expr_bp(right_power);
                        if let ExprKind::Ternary { .. } = left_expr.expr_kind
                            && !self.source_code[left_expr.source_span.get_byte_range()]
                                .starts_with(b"(")
                        {
                            self.report_error(
                                self.make_span_from(start_offset),
                                "unparenthesized nested ternary operators are not allowed; add parentheses",
                            );
                        }
                        ExprKind::Ternary {
                            condition_expr: box_expr(left_expr),
                            then_expr: Some(box_expr(then_expr)),
                            else_expr: box_expr(else_expr),
                        }
                    }
                }
                InfixKind::InstanceOf => {
                    let class_expr = self.parse_expr_bp(right_power);
                    ExprKind::InstanceOf {
                        operand_expr: box_expr(left_expr),
                        class_expr: box_expr(class_expr),
                    }
                }
                InfixKind::Binary(binary_op) => {
                    let right_expr = self.parse_expr_bp(right_power);
                    ExprKind::Binary {
                        binary_op,
                        left_expr: box_expr(left_expr),
                        right_expr: box_expr(right_expr),
                    }
                }
            };
            left_expr = ExprNode {
                expr_kind: infix_expr_kind,
                source_span: self.make_span_from(start_offset),
            };

            if let Some(chain_level) = find_non_associative_level(operator_kind)
                && find_non_associative_level(self.peek_kind()) == Some(chain_level)
            {
                let current_token = self.get_current_token();
                self.report_error(current_token.source_span, "syntax error: comparison operators of the same kind cannot be chained; add parentheses");
            }
        }
        left_expr
    }

    /// Prefix operators and keyword expressions, falling back to a primary
    /// expression with its postfix operators (`$a->b[0]()`).
    fn parse_prefix(&mut self) -> ExprNode {
        let start_offset = self.get_start_offset();
        let current_token = self.get_current_token();
        let prefix_kind = match current_token.token_kind {
            TokenKind::Bang => self.parse_unary(UnaryOp::Not, NOT_OPERAND),
            TokenKind::Minus => self.parse_unary(UnaryOp::Neg, UNARY_OPERAND),
            TokenKind::Plus => self.parse_unary(UnaryOp::Plus, UNARY_OPERAND),
            TokenKind::Tilde => self.parse_unary(UnaryOp::BitNot, UNARY_OPERAND),
            TokenKind::At => self.parse_unary(UnaryOp::Silence, UNARY_OPERAND),
            TokenKind::VoidCast => {
                // `(void)` discards the whole expression after it.
                self.bump_token();
                ExprKind::Cast {
                    cast_kind: CastKind::Void,
                    operand_expr: box_expr(self.parse_expr_bp(BP_LOWEST)),
                }
            }
            TokenKind::IntCast
            | TokenKind::FloatCast
            | TokenKind::StringCast
            | TokenKind::BoolCast
            | TokenKind::ArrayCast
            | TokenKind::ObjectCast
            | TokenKind::UnsetCast => {
                self.bump_token();
                let cast_kind = match current_token.token_kind {
                    TokenKind::IntCast => CastKind::Int,
                    TokenKind::FloatCast => CastKind::Float,
                    TokenKind::StringCast => CastKind::String,
                    TokenKind::BoolCast => CastKind::Bool,
                    TokenKind::ArrayCast => CastKind::Array,
                    TokenKind::ObjectCast => CastKind::Object,
                    _ => CastKind::Unset,
                };
                if cast_kind == CastKind::Unset {
                    self.report_error(
                        current_token.source_span,
                        "the (unset) cast is no longer supported",
                    );
                }
                ExprKind::Cast {
                    cast_kind,
                    operand_expr: box_expr(self.parse_expr_bp(UNARY_OPERAND)),
                }
            }
            TokenKind::PlusPlus | TokenKind::MinusMinus => {
                self.bump_token();
                let inc_dec_op = if current_token.token_kind == TokenKind::PlusPlus {
                    IncDecOp::PreInc
                } else {
                    IncDecOp::PreDec
                };
                ExprKind::IncDec {
                    inc_dec_op,
                    operand_expr: box_expr(self.parse_expr_bp(POSTFIX_ONLY)),
                }
            }
            TokenKind::Print => {
                self.bump_token();
                ExprKind::Print(box_expr(self.parse_expr_bp(PRINT_OPERAND)))
            }
            TokenKind::Yield => {
                self.bump_token();
                self.mark_generator();
                // `yield` has a value only if an expression follows:
                // `yield * -1` is `(yield) * -1`, but `yield -1` yields -1.
                if !can_start_expression(self.peek_kind()) {
                    ExprKind::Yield {
                        key_expr: None,
                        value_expr: None,
                    }
                } else {
                    let first_expr = self.parse_expr_bp(PRINT_OPERAND);
                    if self.eat_kind(TokenKind::DoubleArrow) {
                        let value_expr = self.parse_expr_bp(PRINT_OPERAND);
                        ExprKind::Yield {
                            key_expr: Some(box_expr(first_expr)),
                            value_expr: Some(box_expr(value_expr)),
                        }
                    } else {
                        ExprKind::Yield {
                            key_expr: None,
                            value_expr: Some(box_expr(first_expr)),
                        }
                    }
                }
            }
            TokenKind::YieldFrom => {
                self.bump_token();
                self.mark_generator();
                ExprKind::YieldFrom(box_expr(self.parse_expr_bp(PRINT_OPERAND)))
            }
            TokenKind::Throw => {
                self.bump_token();
                ExprKind::Throw(box_expr(self.parse_expr_bp(BP_LOWEST)))
            }
            TokenKind::Include
            | TokenKind::IncludeOnce
            | TokenKind::Require
            | TokenKind::RequireOnce => {
                self.bump_token();
                let include_kind = match current_token.token_kind {
                    TokenKind::Include => IncludeKind::Include,
                    TokenKind::IncludeOnce => IncludeKind::IncludeOnce,
                    TokenKind::Require => IncludeKind::Require,
                    _ => IncludeKind::RequireOnce,
                };
                ExprKind::Include {
                    include_kind,
                    path_expr: box_expr(self.parse_expr_bp(BP_LOWEST)),
                }
            }
            TokenKind::Clone => return self.parse_clone_expr(),
            TokenKind::New => return self.parse_new_expr(),
            TokenKind::Function | TokenKind::Fn | TokenKind::AttributeStart => {
                return self.parse_closure();
            }
            TokenKind::Static
                if matches!(self.peek_kind_at(1), TokenKind::Function | TokenKind::Fn) =>
            {
                return self.parse_closure();
            }
            TokenKind::Amp => {
                self.report_error(current_token.source_span, "syntax error: unexpected '&'");
                self.bump_token();
                return self.parse_prefix();
            }
            _ => {
                let primary_expr = self.parse_primary();
                return self.parse_postfix(primary_expr, start_offset);
            }
        };
        ExprNode {
            expr_kind: prefix_kind,
            source_span: self.make_span_from(start_offset),
        }
    }

    /// A keyword used as a function name, such as `exit` in `exit(...)`.
    fn make_keyword_name(&self, keyword_token: crate::php_token::PhpToken) -> ExprNode {
        let name_node = NameNode {
            name_kind: NameKind::Unqualified,
            name_text: ByteString::from(self.get_token_text(keyword_token)),
            source_span: keyword_token.source_span,
        };
        ExprNode {
            expr_kind: ExprKind::Name(name_node),
            source_span: keyword_token.source_span,
        }
    }

    fn parse_unary(&mut self, unary_op: UnaryOp, operand_power: u8) -> ExprKind {
        self.bump_token();
        ExprKind::Unary {
            unary_op,
            operand_expr: box_expr(self.parse_expr_bp(operand_power)),
        }
    }

    fn parse_primary(&mut self) -> ExprNode {
        let start_offset = self.get_start_offset();
        let current_token = self.get_current_token();
        let primary_kind = match current_token.token_kind {
            TokenKind::Variable => {
                self.bump_token();
                ExprKind::Variable(ByteString::from(&self.get_token_text(current_token)[1..]))
            }
            TokenKind::Dollar => {
                self.bump_token();
                if self.eat_kind(TokenKind::LBrace) {
                    let inner_expr = self.parse_expr();
                    self.expect_kind(TokenKind::RBrace, "'}'");
                    ExprKind::VariableVariable(box_expr(inner_expr))
                } else if matches!(self.peek_kind(), TokenKind::Variable | TokenKind::Dollar) {
                    ExprKind::VariableVariable(box_expr(self.parse_primary()))
                } else {
                    self.report_expected("a variable after '$'");
                    ExprKind::Error
                }
            }
            TokenKind::IntLiteral => {
                self.bump_token();
                let literal_text = self.get_token_text(current_token);
                if is_invalid_octal(literal_text) {
                    self.report_error(
                        current_token.source_span,
                        "syntax error: invalid numeric literal",
                    );
                }
                parse_int_literal(literal_text)
            }
            TokenKind::FloatLiteral => {
                self.bump_token();
                ExprKind::Float(parse_float_literal(self.get_token_text(current_token)))
            }
            TokenKind::SingleQuotedString
            | TokenKind::DoubleQuotedString
            | TokenKind::Heredoc
            | TokenKind::Nowdoc
            | TokenKind::BacktickString => {
                self.bump_token();
                self.parse_string_literal(current_token)
            }
            TokenKind::Identifier
            | TokenKind::QualifiedName
            | TokenKind::FullyQualifiedName
            | TokenKind::RelativeName => {
                self.bump_token();
                ExprKind::Name(self.make_name_from(current_token))
            }
            TokenKind::Readonly if self.peek_kind_at(1) == TokenKind::LParen => {
                // A call to a function named `readonly`.
                self.bump_token();
                return self.make_keyword_name(current_token);
            }
            TokenKind::Static => {
                // `static::method()`, `new static`, `instanceof static`.
                self.bump_token();
                ExprKind::Name(self.make_name_from(current_token))
            }
            TokenKind::LParen => {
                self.bump_token();
                let inner_expr = self.parse_expr();
                self.expect_kind(TokenKind::RParen, "')'");
                // Keep the parentheses in the span: it matters for checks
                // such as nested ternaries.
                return ExprNode {
                    expr_kind: inner_expr.expr_kind,
                    source_span: self.make_span_from(start_offset),
                };
            }
            TokenKind::LBracket => {
                self.bump_token();
                let array_items = self.parse_array_items(TokenKind::RBracket);
                ExprKind::Array {
                    array_items,
                    is_short: true,
                }
            }
            TokenKind::Array if self.peek_kind_at(1) == TokenKind::LParen => {
                self.bump_token();
                self.bump_token();
                let array_items = self.parse_array_items(TokenKind::RParen);
                ExprKind::Array {
                    array_items,
                    is_short: false,
                }
            }
            TokenKind::List => {
                self.bump_token();
                self.expect_kind(TokenKind::LParen, "'('");
                ExprKind::List(self.parse_array_items(TokenKind::RParen))
            }
            TokenKind::Isset => {
                self.bump_token();
                self.expect_kind(TokenKind::LParen, "'('");
                let mut expr_items = Vec::new();
                while !self.is_at_kind(TokenKind::RParen) && !self.is_at_kind(TokenKind::Eof) {
                    expr_items.push(self.parse_expr());
                    if !self.eat_kind(TokenKind::Comma) {
                        break;
                    }
                }
                self.expect_kind(TokenKind::RParen, "')'");
                ExprKind::Isset(expr_items)
            }
            TokenKind::Empty => {
                self.bump_token();
                ExprKind::Empty(box_expr(self.parse_paren_expr()))
            }
            TokenKind::Eval => {
                self.bump_token();
                ExprKind::Eval(box_expr(self.parse_paren_expr()))
            }
            TokenKind::Exit => {
                self.bump_token();
                if !self.is_at_kind(TokenKind::LParen) {
                    ExprKind::Exit(None)
                } else {
                    // Since PHP 8.4 exit() is a real function: `exit(...)`,
                    // named arguments and spreads are all allowed.
                    match self.parse_arg_item_list() {
                        ArgItemList::List(arg_items) if arg_items.is_empty() => {
                            ExprKind::Exit(None)
                        }
                        ArgItemList::List(arg_items)
                            if arg_items.len() == 1
                                && arg_items[0].arg_name.is_none()
                                && !arg_items[0].is_spread =>
                        {
                            ExprKind::Exit(Some(box_expr(
                                arg_items.into_iter().next().unwrap().value_expr,
                            )))
                        }
                        arg_items => ExprKind::Call {
                            callee_expr: box_expr(self.make_keyword_name(current_token)),
                            arg_items,
                        },
                    }
                }
            }
            TokenKind::Match => self.parse_match_expr(),
            TokenKind::MagicClass
            | TokenKind::MagicDir
            | TokenKind::MagicFile
            | TokenKind::MagicFunction
            | TokenKind::MagicLine
            | TokenKind::MagicMethod
            | TokenKind::MagicNamespace
            | TokenKind::MagicProperty
            | TokenKind::MagicTrait => {
                self.bump_token();
                ExprKind::MagicConst(match current_token.token_kind {
                    TokenKind::MagicClass => MagicConst::Class,
                    TokenKind::MagicDir => MagicConst::Dir,
                    TokenKind::MagicFile => MagicConst::File,
                    TokenKind::MagicFunction => MagicConst::Function,
                    TokenKind::MagicLine => MagicConst::Line,
                    TokenKind::MagicMethod => MagicConst::Method,
                    TokenKind::MagicNamespace => MagicConst::Namespace,
                    TokenKind::MagicProperty => MagicConst::Property,
                    _ => MagicConst::Trait,
                })
            }
            _ => {
                self.report_expected("an expression");
                ExprKind::Error
            }
        };
        ExprNode {
            expr_kind: primary_kind,
            source_span: self.make_span_from(start_offset),
        }
    }

    /// `[i]`, `->x`, `?->x`, `::x`, `(args)`, `++`, `--` after a primary.
    fn parse_postfix(&mut self, mut base_expr: ExprNode, start_offset: u32) -> ExprNode {
        if matches!(base_expr.expr_kind, ExprKind::Error) {
            return base_expr;
        }
        loop {
            let postfix_kind = match self.peek_kind() {
                TokenKind::LBracket => {
                    self.bump_token();
                    let index_expr = (!self.is_at_kind(TokenKind::RBracket))
                        .then(|| box_expr(self.parse_expr()));
                    self.expect_kind(TokenKind::RBracket, "']'");
                    ExprKind::ArrayDim {
                        array_expr: box_expr(base_expr),
                        index_expr,
                    }
                }
                TokenKind::Arrow | TokenKind::NullsafeArrow => {
                    let is_nullsafe = self.bump_token().token_kind == TokenKind::NullsafeArrow;
                    let member_name = self.parse_member_name();
                    if self.is_at_kind(TokenKind::LParen) {
                        let arg_items = self.parse_arg_item_list();
                        ExprKind::MethodCall {
                            object_expr: box_expr(base_expr),
                            method_name: member_name,
                            arg_items,
                            is_nullsafe,
                        }
                    } else {
                        ExprKind::PropertyFetch {
                            object_expr: box_expr(base_expr),
                            property_name: member_name,
                            is_nullsafe,
                        }
                    }
                }
                TokenKind::DoubleColon => {
                    self.bump_token();
                    self.parse_static_member(base_expr)
                }
                TokenKind::LParen => {
                    let arg_items = self.parse_arg_item_list();
                    ExprKind::Call {
                        callee_expr: box_expr(base_expr),
                        arg_items,
                    }
                }
                TokenKind::PlusPlus | TokenKind::MinusMinus => {
                    let inc_dec_op = if self.bump_token().token_kind == TokenKind::PlusPlus {
                        IncDecOp::PostInc
                    } else {
                        IncDecOp::PostDec
                    };
                    let inc_dec_kind = ExprKind::IncDec {
                        inc_dec_op,
                        operand_expr: box_expr(base_expr),
                    };
                    return ExprNode {
                        expr_kind: inc_dec_kind,
                        source_span: self.make_span_from(start_offset),
                    };
                }
                _ => return base_expr,
            };
            base_expr = ExprNode {
                expr_kind: postfix_kind,
                source_span: self.make_span_from(start_offset),
            };
        }
    }

    /// After `Foo::`: a constant, `class`, a static property or a static call.
    fn parse_static_member(&mut self, class_node: ExprNode) -> ExprKind {
        let class_expr = box_expr(class_node);
        match self.peek_kind() {
            TokenKind::Variable | TokenKind::Dollar => {
                let variable_expr = self.parse_primary();
                if self.is_at_kind(TokenKind::LParen) {
                    // `Foo::$method()` calls the method named by `$method`.
                    let arg_items = self.parse_arg_item_list();
                    ExprKind::StaticCall {
                        class_expr,
                        method_name: MemberName::Expr(box_expr(variable_expr)),
                        arg_items,
                    }
                } else {
                    ExprKind::StaticPropertyFetch {
                        class_expr,
                        property_expr: box_expr(variable_expr),
                    }
                }
            }
            TokenKind::LBrace => {
                self.bump_token();
                let member_name = MemberName::Expr(box_expr(self.parse_expr()));
                self.expect_kind(TokenKind::RBrace, "'}'");
                if self.is_at_kind(TokenKind::LParen) {
                    let arg_items = self.parse_arg_item_list();
                    ExprKind::StaticCall {
                        class_expr,
                        method_name: member_name,
                        arg_items,
                    }
                } else {
                    ExprKind::ClassConstFetch {
                        class_expr,
                        const_name: member_name,
                    }
                }
            }
            _ => {
                let member_name =
                    MemberName::Ident(self.parse_ident_or_keyword("a member name after '::'"));
                if self.is_at_kind(TokenKind::LParen) {
                    let arg_items = self.parse_arg_item_list();
                    ExprKind::StaticCall {
                        class_expr,
                        method_name: member_name,
                        arg_items,
                    }
                } else {
                    ExprKind::ClassConstFetch {
                        class_expr,
                        const_name: member_name,
                    }
                }
            }
        }
    }

    /// The name after `->` or `?->`.
    fn parse_member_name(&mut self) -> MemberName {
        match self.peek_kind() {
            TokenKind::Identifier => {
                let name_token = self.bump_token();
                MemberName::Ident(self.make_ident_from(name_token))
            }
            TokenKind::Variable | TokenKind::Dollar => {
                MemberName::Expr(box_expr(self.parse_primary()))
            }
            TokenKind::LBrace => {
                self.bump_token();
                let inner_expr = self.parse_expr();
                self.expect_kind(TokenKind::RBrace, "'}'");
                MemberName::Expr(box_expr(inner_expr))
            }
            _ => {
                let member_ident = self.parse_ident_or_keyword("a property or method name");
                MemberName::Ident(member_ident)
            }
        }
    }

    /// Error recovery inside a bracketed list: skip to the closing token at
    /// this nesting level, without passing a `;` or `{`.
    fn skip_to_closing(&mut self, open_kind: TokenKind, close_kind: TokenKind) {
        let mut nesting_depth = 0;
        loop {
            let next_kind = self.peek_kind();
            if next_kind == TokenKind::Eof
                || next_kind == TokenKind::Semicolon
                || next_kind == TokenKind::LBrace
            {
                return;
            }
            self.bump_token();
            if next_kind == open_kind {
                nesting_depth += 1;
            } else if next_kind == close_kind {
                if nesting_depth == 0 {
                    return;
                }
                nesting_depth -= 1;
            }
        }
    }

    /// Items of `[...]`, `array(...)` or `list(...)`, up to `close_kind`.
    fn parse_array_items(&mut self, close_kind: TokenKind) -> Vec<Option<ArrayItem>> {
        let mut array_items = Vec::new();
        loop {
            if self.is_at_kind(close_kind) || self.is_at_kind(TokenKind::Eof) {
                break;
            }
            if self.eat_kind(TokenKind::Comma) {
                // A skipped slot, as in `[, $second] = $pair`.
                array_items.push(None);
                continue;
            }
            let start_offset = self.get_start_offset();
            let array_item = if self.eat_kind(TokenKind::Ellipsis) {
                ArrayItem {
                    key_expr: None,
                    value_expr: self.parse_expr(),
                    by_ref: false,
                    is_spread: true,
                    source_span: SourceSpan::default(),
                }
            } else {
                let by_ref = self.eat_kind(TokenKind::Amp);
                // Items may be nested destructuring: `list($a, list($b))`.
                self.bare_list_ok = true;
                let first_expr = self.parse_expr();
                if !by_ref && self.eat_kind(TokenKind::DoubleArrow) {
                    let by_ref = self.eat_kind(TokenKind::Amp);
                    self.bare_list_ok = true;
                    let value_expr = self.parse_expr();
                    ArrayItem {
                        key_expr: Some(first_expr),
                        value_expr,
                        by_ref,
                        is_spread: false,
                        source_span: SourceSpan::default(),
                    }
                } else {
                    ArrayItem {
                        key_expr: None,
                        value_expr: first_expr,
                        by_ref,
                        is_spread: false,
                        source_span: SourceSpan::default(),
                    }
                }
            };
            let is_error = matches!(array_item.value_expr.expr_kind, ExprKind::Error);
            array_items.push(Some(ArrayItem {
                source_span: self.make_span_from(start_offset),
                ..array_item
            }));
            if is_error || !self.eat_kind(TokenKind::Comma) {
                break;
            }
        }
        if !self.expect_kind(
            close_kind,
            if close_kind == TokenKind::RBracket {
                "']'"
            } else {
                "')'"
            },
        ) {
            let open_kind = if close_kind == TokenKind::RBracket {
                TokenKind::LBracket
            } else {
                TokenKind::LParen
            };
            self.skip_to_closing(open_kind, close_kind);
        }
        array_items
    }

    fn parse_match_expr(&mut self) -> ExprKind {
        self.bump_token();
        let subject_expr = box_expr(self.parse_paren_expr());
        let mut arm_items = Vec::new();
        self.expect_kind(TokenKind::LBrace, "'{'");
        while !self.is_at_kind(TokenKind::RBrace) && !self.is_at_kind(TokenKind::Eof) {
            let start_offset = self.get_start_offset();
            let condition_items = if self.is_at_kind(TokenKind::Default)
                && matches!(
                    self.peek_kind_at(1),
                    TokenKind::DoubleArrow | TokenKind::Comma
                ) {
                self.bump_token();
                self.eat_kind(TokenKind::Comma);
                None
            } else {
                let mut condition_items = Vec::new();
                loop {
                    condition_items.push(self.parse_expr());
                    if !self.eat_kind(TokenKind::Comma) || self.is_at_kind(TokenKind::DoubleArrow) {
                        break;
                    }
                }
                Some(condition_items)
            };
            if !self.expect_kind(TokenKind::DoubleArrow, "'=>'") {
                self.skip_to_closing(TokenKind::LBrace, TokenKind::RBrace);
                return ExprKind::Match {
                    subject_expr,
                    arm_items,
                };
            }
            let body_expr = self.parse_expr();
            arm_items.push(MatchArm {
                condition_items,
                body_expr,
                source_span: self.make_span_from(start_offset),
            });
            if !self.eat_kind(TokenKind::Comma) {
                break;
            }
        }
        self.expect_kind(TokenKind::RBrace, "'}'");
        ExprKind::Match {
            subject_expr,
            arm_items,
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
        let start_offset = self.get_start_offset();
        let clone_token = self.bump_token();
        if !(self.is_at_kind(TokenKind::LParen) && self.is_paren_group_arg_list()) {
            let operand_expr = box_expr(self.parse_expr_bp(POSTFIX_ONLY));
            return ExprNode {
                expr_kind: ExprKind::Clone {
                    operand_expr,
                    with_expr: None,
                },
                source_span: self.make_span_from(start_offset),
            };
        }
        let arg_items = self.parse_arg_item_list();
        let clone_span = self.make_span_from(start_offset);
        let is_simple = matches!(&arg_items, ArgItemList::List(arg_list)
            if !arg_list.is_empty() && arg_list.len() <= 2 && arg_list.iter().all(|arg_node| arg_node.arg_name.is_none() && !arg_node.is_spread));
        let clone_kind = match arg_items {
            ArgItemList::List(arg_items) if is_simple => {
                let mut arg_items = arg_items.into_iter();
                let operand_expr = box_expr(arg_items.next().unwrap().value_expr);
                let with_expr = arg_items
                    .next()
                    .map(|with_arg| box_expr(with_arg.value_expr));
                ExprKind::Clone {
                    operand_expr,
                    with_expr,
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
            expr_kind: clone_kind,
            source_span: clone_span,
        }
    }

    /// At `(`: does the group look like an argument list rather than a
    /// parenthesized expression? See [`Self::parse_clone_expr`].
    fn is_paren_group_arg_list(&self) -> bool {
        let first_kind = self.peek_kind_at(1);
        if first_kind == TokenKind::Ellipsis {
            return true; // `(...)` or `(...$args)`
        }
        if (first_kind == TokenKind::Identifier || first_kind.is_keyword())
            && self.peek_kind_at(2) == TokenKind::Colon
        {
            return true; // named argument
        }
        let mut nesting_depth = 0usize;
        let mut lookahead_index = 1;
        loop {
            match self.peek_kind_at(lookahead_index) {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => nesting_depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    if nesting_depth == 0 {
                        return false;
                    }
                    nesting_depth -= 1;
                }
                TokenKind::Comma if nesting_depth == 0 => return true,
                TokenKind::Eof => return false,
                _ => {}
            }
            lookahead_index += 1;
        }
    }

    fn parse_new_expr(&mut self) -> ExprNode {
        let start_offset = self.get_start_offset();
        self.bump_token();
        if matches!(
            self.peek_kind(),
            TokenKind::Class | TokenKind::AttributeStart
        ) || (matches!(
            self.peek_kind(),
            TokenKind::Readonly | TokenKind::Final | TokenKind::Abstract
        ) && self.peek_kind_at(1) == TokenKind::Class)
        {
            let (class_decl, arg_items) = self.parse_anonymous_class();
            let new_expr = ExprNode {
                expr_kind: ExprKind::New {
                    new_class: NewClass::Anonymous(Box::new(class_decl)),
                    arg_items,
                },
                source_span: self.make_span_from(start_offset),
            };
            return self.parse_postfix(new_expr, start_offset);
        }

        let class_start = self.get_start_offset();
        // PHP's `new_variable` grammar: a variable, or `Name::$prop`,
        // followed by `[...]`, `->prop` or `::$prop`, but no calls:
        // `new $obj->cls[0]`, `new static::$builder(...)`.
        let (base_expr, is_chainable) = match self.peek_kind() {
            TokenKind::Identifier
            | TokenKind::QualifiedName
            | TokenKind::FullyQualifiedName
            | TokenKind::RelativeName
            | TokenKind::Static => {
                let name_token = self.bump_token();
                let name_expr = ExprNode {
                    expr_kind: ExprKind::Name(self.make_name_from(name_token)),
                    source_span: name_token.source_span,
                };
                let is_static_prop = self.is_at_kind(TokenKind::DoubleColon)
                    && matches!(
                        self.peek_kind_at(1),
                        TokenKind::Variable | TokenKind::Dollar
                    );
                (name_expr, is_static_prop)
            }
            TokenKind::LParen => {
                self.bump_token();
                let inner_expr = self.parse_expr();
                self.expect_kind(TokenKind::RParen, "')'");
                (inner_expr, false)
            }
            TokenKind::Variable | TokenKind::Dollar => (self.parse_primary(), true),
            _ => {
                self.report_expected("a class name after 'new'");
                return ExprNode {
                    expr_kind: ExprKind::Error,
                    source_span: self.make_span_from(start_offset),
                };
            }
        };
        let mut class_expr = base_expr;
        if is_chainable {
            loop {
                let chain_kind = match self.peek_kind() {
                    TokenKind::LBracket => {
                        self.bump_token();
                        let index_expr = Some(box_expr(self.parse_expr()));
                        self.expect_kind(TokenKind::RBracket, "']'");
                        ExprKind::ArrayDim {
                            array_expr: box_expr(class_expr),
                            index_expr,
                        }
                    }
                    TokenKind::Arrow | TokenKind::NullsafeArrow => {
                        let is_nullsafe = self.bump_token().token_kind == TokenKind::NullsafeArrow;
                        let property_name = self.parse_member_name();
                        ExprKind::PropertyFetch {
                            object_expr: box_expr(class_expr),
                            property_name,
                            is_nullsafe,
                        }
                    }
                    TokenKind::DoubleColon
                        if matches!(
                            self.peek_kind_at(1),
                            TokenKind::Variable | TokenKind::Dollar
                        ) =>
                    {
                        self.bump_token();
                        let property_expr = box_expr(self.parse_primary());
                        ExprKind::StaticPropertyFetch {
                            class_expr: box_expr(class_expr),
                            property_expr,
                        }
                    }
                    _ => break,
                };
                class_expr = ExprNode {
                    expr_kind: chain_kind,
                    source_span: self.make_span_from(class_start),
                };
            }
        }
        let arg_items = self
            .is_at_kind(TokenKind::LParen)
            .then(|| self.parse_arg_item_list());
        let has_arg_item = arg_items.is_some();
        let new_expr = ExprNode {
            expr_kind: ExprKind::New {
                new_class: NewClass::Expr(box_expr(class_expr)),
                arg_items,
            },
            source_span: self.make_span_from(start_offset),
        };
        // PHP 8.4: `new Foo()->bar()` without wrapping parentheses, but only
        // when the arguments' parentheses are present.
        if has_arg_item {
            self.parse_postfix(new_expr, start_offset)
        } else {
            new_expr
        }
    }

    /// Closures and arrow functions, with optional attributes and `static`.
    fn parse_closure(&mut self) -> ExprNode {
        let start_offset = self.get_start_offset();
        let attribute_items = self.parse_attribute_items();
        let is_static = self.eat_kind(TokenKind::Static);
        let closure_kind = if self.eat_kind(TokenKind::Function) {
            let by_ref = self.eat_kind(TokenKind::Amp);
            let param_items = self.parse_param_items();
            let mut use_items = Vec::new();
            if self.eat_kind(TokenKind::Use) {
                self.expect_kind(TokenKind::LParen, "'('");
                while !self.is_at_kind(TokenKind::RParen) && !self.is_at_kind(TokenKind::Eof) {
                    let by_ref = self.eat_kind(TokenKind::Amp);
                    let var_name = self.parse_variable_ident("a variable to capture");
                    use_items.push(ClosureUse { var_name, by_ref });
                    if !self.eat_kind(TokenKind::Comma) {
                        break;
                    }
                }
                self.expect_kind(TokenKind::RParen, "')'");
            }
            let return_type = self.parse_optional_return_type();
            self.begin_function_body();
            let body_items = self.parse_block();
            let is_generator = self.end_function_body();
            ExprKind::Closure(Box::new(ClosureNode {
                attribute_items,
                is_static,
                by_ref,
                param_items,
                use_items,
                return_type,
                body_items,
                is_generator,
            }))
        } else if self.eat_kind(TokenKind::Fn) {
            let by_ref = self.eat_kind(TokenKind::Amp);
            let param_items = self.parse_param_items();
            let return_type = self.parse_optional_return_type();
            self.expect_kind(TokenKind::DoubleArrow, "'=>'");
            self.begin_function_body();
            let body_expr = self.parse_expr_bp(BP_LOWEST);
            let is_generator = self.end_function_body();
            ExprKind::ArrowFn(Box::new(ArrowFn {
                attribute_items,
                is_static,
                by_ref,
                param_items,
                return_type,
                body_expr,
                is_generator,
            }))
        } else {
            self.report_expected("'function' or 'fn' after attributes");
            ExprKind::Error
        };
        let closure_expr = ExprNode {
            expr_kind: closure_kind,
            source_span: self.make_span_from(start_offset),
        };
        self.parse_postfix(closure_expr, start_offset)
    }
}

/// `08` or `0o19`: an octal literal with a digit 8 or 9.
fn is_invalid_octal(literal_text: &[u8]) -> bool {
    let digit_items = match literal_text {
        [b'0', b'o' | b'O', rest_items @ ..] => rest_items,
        [b'0', rest_items @ ..] if !rest_items.is_empty() && rest_items[0].is_ascii_digit() => {
            rest_items
        }
        _ => return false,
    };
    digit_items
        .iter()
        .any(|&digit_byte| digit_byte == b'8' || digit_byte == b'9')
}

/// Integer literal text to a value. Like PHP, a value too large for an
/// integer becomes a float.
fn parse_int_literal(literal_text: &[u8]) -> ExprKind {
    let clean_text: String = literal_text
        .iter()
        .filter(|&&text_byte| text_byte != b'_')
        .map(|&text_byte| text_byte as char)
        .collect();
    let lower_text = clean_text.to_ascii_lowercase();
    let (digit_text, number_radix) = if let Some(hex_text) = lower_text.strip_prefix("0x") {
        (hex_text, 16)
    } else if let Some(bin_text) = lower_text.strip_prefix("0b") {
        (bin_text, 2)
    } else if let Some(oct_text) = lower_text.strip_prefix("0o") {
        (oct_text, 8)
    } else if lower_text.len() > 1 && lower_text.starts_with('0') {
        (&lower_text[1..], 8)
    } else {
        (lower_text.as_str(), 10)
    };
    match i64::from_str_radix(digit_text, number_radix) {
        Ok(int_value) => ExprKind::Int(int_value),
        // Overflow: the value becomes a float, computed exactly like PHP.
        // Decimal literals are correctly rounded (strtod). Hex accumulates
        // `value * 16 + digit`. Binary and octal compute
        // `value * radix + c - '0'` on the character code, which C evaluates
        // as `(value * radix + c) - 48` and which rounds differently.
        Err(_) if number_radix == 10 => {
            ExprKind::Float(digit_text.parse().unwrap_or(f64::INFINITY))
        }
        Err(_) if number_radix == 16 => ExprKind::Float(
            digit_text
                .chars()
                .filter_map(|digit_char| digit_char.to_digit(16))
                .fold(0f64, |acc_value, digit_value| {
                    acc_value * 16.0 + digit_value as f64
                }),
        ),
        Err(_) => ExprKind::Float(digit_text.bytes().fold(0f64, |acc_value, digit_byte| {
            (acc_value * number_radix as f64 + digit_byte as f64) - b'0' as f64
        })),
    }
}

fn parse_float_literal(literal_text: &[u8]) -> f64 {
    let clean_text: String = literal_text
        .iter()
        .filter(|&&text_byte| text_byte != b'_')
        .map(|&text_byte| text_byte as char)
        .collect();
    clean_text.parse().unwrap_or(0.0)
}

#[cfg(test)]
mod number_test {
    use super::*;

    #[test]
    fn check_integer_literal() {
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
        let all_ones_literal = format!("0b{}", "1".repeat(64));
        assert_eq!(
            parse_int_literal(all_ones_literal.as_bytes()),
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
    fn check_float_literal() {
        assert_eq!(parse_float_literal(b"1.5"), 1.5);
        assert_eq!(parse_float_literal(b".5"), 0.5);
        assert_eq!(parse_float_literal(b"1."), 1.0);
        assert_eq!(parse_float_literal(b"1e3"), 1000.0);
        assert_eq!(parse_float_literal(b"1_000.5"), 1000.5);
    }
}
