//! Statements: control flow, declarations, namespaces and `use`.

use super::PhpParser;
use crate::php_token::TokenKind;
use crate::syntax_tree::*;

impl PhpParser<'_> {
    /// The whole file.
    pub(super) fn parse_top_level_items(&mut self) -> Vec<StmtNode> {
        let mut stmt_items = Vec::new();
        while !self.is_at_kind(TokenKind::Eof) {
            if self.eat_kind(TokenKind::CloseTag) {
                continue;
            }
            if self.is_at_kind(TokenKind::RBrace) {
                let stray_token = self.bump_token();
                self.report_error(stray_token.source_span, "syntax error: unexpected '}'");
                continue;
            }
            stmt_items.push(self.parse_statement());
        }
        stmt_items
    }

    /// `{ statements }` as the body of a function, loop, `if`...
    pub(super) fn parse_block(&mut self) -> Vec<StmtNode> {
        self.body_depth += 1;
        let stmt_items = self.parse_braced_statement_items();
        self.body_depth -= 1;
        stmt_items
    }

    pub(super) fn parse_statement(&mut self) -> StmtNode {
        let start_offset = self.get_start_offset();
        if !self.enter_nesting() {
            return StmtNode {
                stmt_kind: StmtKind::Error,
                source_span: self.make_span_from(start_offset),
            };
        }
        let before_index = self.token_index;
        let stmt_kind = super::grow_stack(|| self.parse_statement_kind());
        self.leave_nesting();
        if self.token_index == before_index {
            // Nothing was consumed: skip a token to guarantee progress.
            let skipped_token = self.bump_token();
            let found_text = self.describe_token(skipped_token);
            self.report_error(
                skipped_token.source_span,
                format!("syntax error: unexpected {found_text}"),
            );
        }
        StmtNode {
            stmt_kind,
            source_span: self.make_span_from(start_offset),
        }
    }

    pub(super) fn parse_function_declaration(
        &mut self,
        attribute_items: Vec<AttributeNode>,
        doc_comment: Option<ByteString>,
    ) -> FunctionDecl {
        let start_offset = self.get_start_offset();
        self.expect_kind(TokenKind::Function, "'function'");
        let by_ref = self.eat_kind(TokenKind::Amp);
        let function_name = if self.is_at_kind(TokenKind::Readonly) {
            let name_token = self.bump_token();
            self.make_ident_from(name_token)
        } else {
            self.parse_ident("a function name")
        };
        let param_items = self.parse_param_items();
        let return_type = self.parse_optional_return_type();
        self.begin_function_body();
        let body_items = Some(self.parse_block());
        let is_generator = self.end_function_body();
        FunctionDecl {
            attribute_items,
            modifier_set: ModifierSet::default(),
            by_ref,
            function_name,
            param_items,
            return_type,
            body_items,
            doc_comment,
            source_span: self.make_span_from(start_offset),
            is_generator,
        }
    }

    /// `A = 1, B = 2` (after `const`). Class constants may be named with
    /// keywords (`const LIST = 1`); top-level constants may not.
    pub(super) fn parse_const_items(&mut self, keyword_allowed: bool) -> Vec<ConstItem> {
        let mut const_items = Vec::new();
        loop {
            let const_name = if keyword_allowed {
                self.parse_ident_or_keyword("a constant name")
            } else {
                self.parse_ident("a constant name")
            };
            self.expect_kind(TokenKind::Eq, "'='");
            let value_expr = self.parse_expr();
            const_items.push(ConstItem {
                const_name,
                value_expr,
            });
            if !self.eat_kind(TokenKind::Comma) {
                break;
            }
        }
        const_items
    }

    /// Statements until one of `end_kind_items` (not consumed) or end of file.
    fn parse_statement_items_until(&mut self, end_kind_items: &[TokenKind]) -> Vec<StmtNode> {
        let mut stmt_items = Vec::new();
        while !self.is_at_kind(TokenKind::Eof) && !end_kind_items.contains(&self.peek_kind()) {
            if self.eat_kind(TokenKind::CloseTag) {
                continue;
            }
            if self.is_at_kind(TokenKind::RBrace) {
                // A stray `}` in alternative syntax: report and skip it.
                let stray_token = self.bump_token();
                self.report_error(stray_token.source_span, "syntax error: unexpected '}'");
                continue;
            }
            stmt_items.push(self.parse_statement());
        }
        stmt_items
    }

    fn parse_braced_statement_items(&mut self) -> Vec<StmtNode> {
        if !self.expect_kind(TokenKind::LBrace, "'{'") {
            return Vec::new();
        }
        let stmt_items = self.parse_statement_items_until(&[TokenKind::RBrace]);
        self.expect_kind(TokenKind::RBrace, "'}'");
        stmt_items
    }

    /// Statements in a body: `const`, `use` and `namespace` not allowed.
    fn parse_body_statement_items_until(&mut self, end_kind_items: &[TokenKind]) -> Vec<StmtNode> {
        self.body_depth += 1;
        let stmt_items = self.parse_statement_items_until(end_kind_items);
        self.body_depth -= 1;
        stmt_items
    }

    /// The body of `if`/`while`/`for`/...: a single statement, or with
    /// `alt_end_kind` set, `: statements endX;` (alternative syntax).
    fn parse_control_body(&mut self, alt_end_kind: TokenKind) -> Vec<StmtNode> {
        if self.eat_kind(TokenKind::Colon) {
            let stmt_items = self.parse_body_statement_items_until(&[alt_end_kind]);
            self.expect_kind(
                alt_end_kind,
                &format!("'{}'", get_end_keyword(alt_end_kind)),
            );
            self.expect_semicolon();
            stmt_items
        } else {
            self.parse_embedded_statement()
        }
    }

    /// One statement used as a body. A `{ }` block is flattened.
    fn parse_embedded_statement(&mut self) -> Vec<StmtNode> {
        self.body_depth += 1;
        let parsed_stmt = self.parse_statement();
        self.body_depth -= 1;
        match parsed_stmt.stmt_kind {
            StmtKind::Block(block_items) => block_items,
            _ => vec![parsed_stmt],
        }
    }

    fn parse_statement_kind(&mut self) -> StmtKind {
        match self.peek_kind() {
            TokenKind::LBrace => StmtKind::Block(self.parse_block()),
            TokenKind::Semicolon => {
                self.bump_token();
                StmtKind::Nop
            }
            TokenKind::InlineHtml => {
                let html_token = self.bump_token();
                StmtKind::InlineHtml(ByteString::from(self.get_token_text(html_token)))
            }
            TokenKind::OpenTagWithEcho => {
                self.bump_token();
                let expr_items = self.parse_expr_items();
                self.expect_semicolon();
                StmtKind::Echo(expr_items)
            }
            TokenKind::Echo => {
                self.bump_token();
                let expr_items = self.parse_expr_items();
                self.expect_semicolon();
                StmtKind::Echo(expr_items)
            }
            TokenKind::If => self.parse_if_statement(),
            TokenKind::While => {
                self.bump_token();
                let condition_expr = self.parse_paren_expr();
                let body_items = self.parse_control_body(TokenKind::EndWhile);
                StmtKind::While {
                    condition_expr,
                    body_items,
                }
            }
            TokenKind::Do => {
                self.bump_token();
                let body_items = self.parse_embedded_statement();
                self.expect_kind(TokenKind::While, "'while'");
                let condition_expr = self.parse_paren_expr();
                self.expect_semicolon();
                StmtKind::DoWhile {
                    body_items,
                    condition_expr,
                }
            }
            TokenKind::For => self.parse_for_statement(),
            TokenKind::Foreach => self.parse_foreach_statement(),
            TokenKind::Switch => self.parse_switch_statement(),
            TokenKind::Try => self.parse_try_statement(),
            TokenKind::Return => {
                self.bump_token();
                let return_value = self.parse_optional_expr();
                self.expect_semicolon();
                StmtKind::Return(return_value)
            }
            TokenKind::Break | TokenKind::Continue => {
                let is_break = self.bump_token().token_kind == TokenKind::Break;
                let level_expr = self.parse_optional_expr();
                self.expect_semicolon();
                if is_break {
                    StmtKind::Break(level_expr)
                } else {
                    StmtKind::Continue(level_expr)
                }
            }
            TokenKind::Global => {
                // Only simple variables: `global $a, $$b, ${'c'};`
                self.bump_token();
                let mut var_items = Vec::new();
                loop {
                    if matches!(self.peek_kind(), TokenKind::Variable | TokenKind::Dollar) {
                        var_items.push(self.parse_simple_variable());
                    } else {
                        self.report_expected("a variable");
                        break;
                    }
                    if !self.eat_kind(TokenKind::Comma) {
                        break;
                    }
                }
                self.expect_semicolon();
                StmtKind::Global(var_items)
            }
            TokenKind::Static if self.peek_kind_at(1) == TokenKind::Variable => {
                self.parse_static_var_items()
            }
            TokenKind::Unset => {
                self.bump_token();
                self.expect_kind(TokenKind::LParen, "'('");
                let mut expr_items = Vec::new();
                while !self.is_at_kind(TokenKind::RParen) && !self.is_at_kind(TokenKind::Eof) {
                    let unset_expr = self.parse_expr();
                    if !matches!(
                        unset_expr.expr_kind,
                        ExprKind::Variable(_)
                            | ExprKind::VariableVariable(_)
                            | ExprKind::ArrayDim { .. }
                            | ExprKind::PropertyFetch { .. }
                            | ExprKind::StaticPropertyFetch { .. }
                            | ExprKind::Error
                    ) {
                        self.report_error(unset_expr.source_span, "syntax error: unset() can only remove variables, array elements and properties");
                    }
                    expr_items.push(unset_expr);
                    if !self.eat_kind(TokenKind::Comma) {
                        break;
                    }
                }
                self.expect_kind(TokenKind::RParen, "')'");
                self.expect_semicolon();
                StmtKind::Unset(expr_items)
            }
            TokenKind::Goto => {
                self.bump_token();
                let label_name = self.parse_ident("a label name");
                self.expect_semicolon();
                StmtKind::Goto(label_name)
            }
            TokenKind::Identifier if self.peek_kind_at(1) == TokenKind::Colon => {
                let label_token = self.bump_token();
                self.bump_token();
                StmtKind::Label(self.make_ident_from(label_token))
            }
            TokenKind::Declare => self.parse_declare_statement(),
            TokenKind::Namespace
                if matches!(
                    self.peek_kind_at(1),
                    TokenKind::Identifier | TokenKind::QualifiedName | TokenKind::LBrace
                ) || self.peek_kind_at(1).is_keyword() =>
            {
                self.parse_namespace_statement()
            }
            TokenKind::Use | TokenKind::Const | TokenKind::Namespace | TokenKind::HaltCompiler
                if self.body_depth > 0 && self.check_top_level_only() =>
            {
                let keyword_token = self.bump_token();
                let found_text = self.describe_token(keyword_token);
                self.report_error(keyword_token.source_span, format!("syntax error: unexpected {found_text}; it is only allowed at the top level of a file"));
                self.recover_to_statement_end();
                StmtKind::Error
            }
            TokenKind::Use => self.parse_use_statement(),
            TokenKind::Const => self.parse_const_statement(Vec::new()),
            TokenKind::VoidCast => {
                // PHP 8.5: `(void) expr;` is a statement.
                self.void_ok = true;
                let cast_expr = self.parse_expr();
                self.expect_semicolon();
                StmtKind::Expr(cast_expr)
            }
            TokenKind::Function if self.is_function_declaration() => {
                let doc_comment = self.find_doc_comment();
                StmtKind::Function(Box::new(
                    self.parse_function_declaration(Vec::new(), doc_comment),
                ))
            }
            TokenKind::Abstract
            | TokenKind::Final
            | TokenKind::Readonly
            | TokenKind::Class
            | TokenKind::Interface
            | TokenKind::Trait
            | TokenKind::Enum
                if self.is_class_declaration() =>
            {
                let doc_comment = self.find_doc_comment();
                StmtKind::Class(Box::new(
                    self.parse_class_declaration(Vec::new(), doc_comment),
                ))
            }
            TokenKind::AttributeStart => self.parse_attributed_statement(),
            TokenKind::HaltCompiler => {
                self.bump_token();
                self.expect_kind(TokenKind::LParen, "'('");
                self.expect_kind(TokenKind::RParen, "')'");
                let data_offset = self.get_current_token().source_span.start_offset;
                if !(self.eat_kind(TokenKind::Semicolon) || self.eat_kind(TokenKind::CloseTag)) {
                    self.report_expected("';'");
                }
                let data_offset = if self.is_at_kind(TokenKind::InlineHtml) {
                    self.get_start_offset()
                } else {
                    data_offset.max(self.prev_end)
                };
                // Everything after this is raw data, not code.
                self.token_index = self.token_items.len() - 1;
                StmtKind::HaltCompiler { data_offset }
            }
            _ => {
                let parsed_expr = self.parse_expr();
                if matches!(parsed_expr.expr_kind, ExprKind::Error) {
                    self.recover_to_statement_end();
                    return StmtKind::Error;
                }
                self.expect_semicolon();
                StmtKind::Expr(parsed_expr)
            }
        }
    }

    fn is_function_declaration(&self) -> bool {
        // `readonly` is the one keyword allowed as a function name.
        match self.peek_kind_at(1) {
            TokenKind::Identifier | TokenKind::Readonly => true,
            TokenKind::Amp => matches!(
                self.peek_kind_at(2),
                TokenKind::Identifier | TokenKind::Readonly
            ),
            // `function list()` etc. is not valid for functions; PHP reports it.
            _ => false,
        }
    }

    /// `abstract class`, `final readonly class`, `enum X`... but not
    /// `readonly function` or an expression.
    fn is_class_declaration(&self) -> bool {
        let mut token_offset = 0;
        while matches!(
            self.peek_kind_at(token_offset),
            TokenKind::Abstract | TokenKind::Final | TokenKind::Readonly
        ) {
            token_offset += 1;
        }
        matches!(
            self.peek_kind_at(token_offset),
            TokenKind::Class | TokenKind::Interface | TokenKind::Trait | TokenKind::Enum
        ) && (token_offset > 0 || self.peek_kind_at(token_offset + 1) != TokenKind::LParen)
    }

    /// `#[Attr]` before a function, class or closure.
    fn parse_attributed_statement(&mut self) -> StmtKind {
        let doc_comment = self.find_doc_comment();
        let checkpoint_index = self.token_index;
        let attribute_items = self.parse_attribute_items();
        let doc_comment = self.find_doc_comment().or(doc_comment);
        if self.is_at_kind(TokenKind::Function) && self.is_function_declaration() {
            return StmtKind::Function(Box::new(
                self.parse_function_declaration(attribute_items, doc_comment),
            ));
        }
        if self.is_class_declaration() {
            return StmtKind::Class(Box::new(
                self.parse_class_declaration(attribute_items, doc_comment),
            ));
        }
        if self.is_at_kind(TokenKind::Const) {
            if self.body_depth > 0 {
                let const_token = self.get_current_token();
                self.report_error(const_token.source_span, "syntax error: unexpected 'const'; it is only allowed at the top level of a file");
            }
            return self.parse_const_statement(attribute_items);
        }
        // An attributed closure or arrow function used as an expression.
        self.token_index = checkpoint_index;
        self.prev_end = self.token_items[checkpoint_index.saturating_sub(1)]
            .source_span
            .end_offset;
        let parsed_expr = self.parse_expr();
        self.expect_semicolon();
        StmtKind::Expr(parsed_expr)
    }

    fn parse_if_statement(&mut self) -> StmtKind {
        self.bump_token();
        let condition_expr = self.parse_paren_expr();
        if self.eat_kind(TokenKind::Colon) {
            // Alternative syntax: if (..): ... elseif (..): ... else: ... endif;
            let end_kind_items = [TokenKind::ElseIf, TokenKind::Else, TokenKind::EndIf];
            let then_items = self.parse_statement_items_until(&end_kind_items);
            let mut elseif_items = Vec::new();
            let mut else_items = None;
            while self.eat_kind(TokenKind::ElseIf) {
                let elseif_condition = self.parse_paren_expr();
                self.expect_kind(TokenKind::Colon, "':'");
                elseif_items.push((
                    elseif_condition,
                    self.parse_statement_items_until(&end_kind_items),
                ));
            }
            if self.eat_kind(TokenKind::Else) {
                self.expect_kind(TokenKind::Colon, "':'");
                else_items = Some(self.parse_statement_items_until(&[TokenKind::EndIf]));
            }
            self.expect_kind(TokenKind::EndIf, "'endif'");
            self.expect_semicolon();
            return StmtKind::If {
                condition_expr,
                then_items,
                elseif_items,
                else_items,
            };
        }
        let then_items = self.parse_embedded_statement();
        let mut elseif_items = Vec::new();
        let mut else_items = None;
        loop {
            if self.eat_kind(TokenKind::ElseIf) {
                let elseif_condition = self.parse_paren_expr();
                elseif_items.push((elseif_condition, self.parse_embedded_statement()));
            } else if self.eat_kind(TokenKind::Else) {
                else_items = Some(self.parse_embedded_statement());
                break;
            } else {
                break;
            }
        }
        StmtKind::If {
            condition_expr,
            then_items,
            elseif_items,
            else_items,
        }
    }

    fn parse_for_statement(&mut self) -> StmtKind {
        self.bump_token();
        self.expect_kind(TokenKind::LParen, "'('");
        let init_items = self.parse_for_expr_items(TokenKind::Semicolon);
        self.expect_kind(TokenKind::Semicolon, "';'");
        let condition_items = self.parse_for_expr_items(TokenKind::Semicolon);
        // The last condition is the loop test, so it can't be discarded.
        if let Some(ExprNode {
            expr_kind:
                ExprKind::Cast {
                    cast_kind: CastKind::Void,
                    ..
                },
            source_span: cast_span,
        }) = condition_items.last()
        {
            self.report_error(
                *cast_span,
                "syntax error: a (void) cast cannot be the loop condition",
            );
        }
        self.expect_kind(TokenKind::Semicolon, "';'");
        let step_items = self.parse_for_expr_items(TokenKind::RParen);
        self.expect_kind(TokenKind::RParen, "')'");
        let body_items = self.parse_control_body(TokenKind::EndFor);
        StmtKind::For {
            init_items,
            condition_items,
            step_items,
            body_items,
        }
    }

    fn parse_for_expr_items(&mut self, end_kind: TokenKind) -> Vec<ExprNode> {
        let mut expr_items = Vec::new();
        if self.is_at_kind(end_kind) {
            return expr_items;
        }
        loop {
            self.void_ok = true;
            expr_items.push(self.parse_expr());
            if !self.eat_kind(TokenKind::Comma) {
                return expr_items;
            }
        }
    }

    fn parse_foreach_statement(&mut self) -> StmtKind {
        self.bump_token();
        self.expect_kind(TokenKind::LParen, "'('");
        let subject_expr = self.parse_expr();
        self.expect_kind(TokenKind::As, "'as'");
        let mut by_ref = self.eat_kind(TokenKind::Amp);
        self.bare_list_ok = true;
        let mut value_expr = self.parse_expr();
        let mut key_expr = None;
        if self.eat_kind(TokenKind::DoubleArrow) {
            if by_ref {
                self.report_error(
                    value_expr.source_span,
                    "a foreach key cannot be taken by reference",
                );
            }
            key_expr = Some(value_expr);
            by_ref = self.eat_kind(TokenKind::Amp);
            self.bare_list_ok = true;
            value_expr = self.parse_expr();
        }
        self.expect_kind(TokenKind::RParen, "')'");
        let body_items = self.parse_control_body(TokenKind::EndForeach);
        StmtKind::Foreach {
            subject_expr,
            key_expr,
            value_expr,
            by_ref,
            body_items,
        }
    }

    fn parse_switch_statement(&mut self) -> StmtKind {
        self.bump_token();
        let subject_expr = self.parse_paren_expr();
        let is_alternative = if self.eat_kind(TokenKind::Colon) {
            true
        } else {
            self.expect_kind(TokenKind::LBrace, "'{'");
            false
        };
        let end_kind = if is_alternative {
            TokenKind::EndSwitch
        } else {
            TokenKind::RBrace
        };
        self.eat_kind(TokenKind::Semicolon);
        let mut case_items = Vec::new();
        while !self.is_at_kind(end_kind) && !self.is_at_kind(TokenKind::Eof) {
            let start_offset = self.get_start_offset();
            let case_condition = if self.eat_kind(TokenKind::Case) {
                Some(self.parse_expr())
            } else if self.eat_kind(TokenKind::Default) {
                None
            } else {
                self.report_expected("'case' or 'default'");
                self.recover_to_statement_end();
                continue;
            };
            if !(self.eat_kind(TokenKind::Colon) || self.eat_kind(TokenKind::Semicolon)) {
                self.report_expected("':'");
            }
            let body_items =
                self.parse_statement_items_until(&[TokenKind::Case, TokenKind::Default, end_kind]);
            case_items.push(SwitchCase {
                case_condition,
                body_items,
                source_span: self.make_span_from(start_offset),
            });
        }
        if is_alternative {
            self.expect_kind(TokenKind::EndSwitch, "'endswitch'");
            self.expect_semicolon();
        } else {
            self.expect_kind(TokenKind::RBrace, "'}'");
        }
        StmtKind::Switch {
            subject_expr,
            case_items,
        }
    }

    fn parse_try_statement(&mut self) -> StmtKind {
        self.bump_token();
        let body_items = self.parse_block();
        let mut catch_items = Vec::new();
        while self.is_at_kind(TokenKind::Catch) {
            let start_offset = self.get_start_offset();
            self.bump_token();
            self.expect_kind(TokenKind::LParen, "'('");
            let mut type_items = vec![self.parse_name("an exception class")];
            while self.eat_kind(TokenKind::Pipe) {
                type_items.push(self.parse_name("an exception class"));
            }
            let var_name = self
                .is_at_kind(TokenKind::Variable)
                .then(|| self.parse_variable_ident("a variable"));
            self.expect_kind(TokenKind::RParen, "')'");
            let catch_body_items = self.parse_block();
            catch_items.push(CatchClause {
                type_items,
                var_name,
                body_items: catch_body_items,
                source_span: self.make_span_from(start_offset),
            });
        }
        let finally_items = self
            .eat_kind(TokenKind::Finally)
            .then(|| self.parse_block());
        // `try` without either is a compile error (as in PHP's grammar).
        StmtKind::Try {
            body_items,
            catch_items,
            finally_items,
        }
    }

    fn parse_static_var_items(&mut self) -> StmtKind {
        self.bump_token();
        let mut var_items = Vec::new();
        loop {
            let var_name = self.parse_variable_ident("a variable");
            let default_value = self.eat_kind(TokenKind::Eq).then(|| self.parse_expr());
            var_items.push(StaticVar {
                var_name,
                default_value,
            });
            if !self.eat_kind(TokenKind::Comma) {
                break;
            }
        }
        self.expect_semicolon();
        StmtKind::StaticVars(var_items)
    }

    fn parse_declare_statement(&mut self) -> StmtKind {
        self.bump_token();
        self.expect_kind(TokenKind::LParen, "'('");
        let mut directive_items = Vec::new();
        while !self.is_at_kind(TokenKind::RParen) && !self.is_at_kind(TokenKind::Eof) {
            let directive_name = self.parse_ident("a declare directive like strict_types");
            self.expect_kind(TokenKind::Eq, "'='");
            directive_items.push((directive_name, self.parse_expr()));
            if !self.eat_kind(TokenKind::Comma) {
                break;
            }
        }
        self.expect_kind(TokenKind::RParen, "')'");
        let body_items = if self.is_at_kind(TokenKind::LBrace) {
            Some(self.parse_block())
        } else if self.eat_kind(TokenKind::Colon) {
            let stmt_items = self.parse_statement_items_until(&[TokenKind::EndDeclare]);
            self.expect_kind(TokenKind::EndDeclare, "'enddeclare'");
            self.expect_semicolon();
            Some(stmt_items)
        } else {
            self.expect_semicolon();
            None
        };
        StmtKind::Declare {
            directive_items,
            body_items,
        }
    }

    fn parse_namespace_statement(&mut self) -> StmtKind {
        self.bump_token();
        // Keywords are valid namespace names: `namespace fn;`
        let namespace_name = (!self.is_at_kind(TokenKind::LBrace)).then(|| {
            if self.peek_kind().is_keyword() {
                let keyword_token = self.bump_token();
                NameNode {
                    name_kind: NameKind::Unqualified,
                    name_text: ByteString::from(self.get_token_text(keyword_token)),
                    source_span: keyword_token.source_span,
                }
            } else {
                self.parse_name("a namespace name")
            }
        });
        if self.is_at_kind(TokenKind::LBrace) {
            // A braced namespace body is still top level.
            StmtKind::Namespace {
                namespace_name,
                body_items: Some(self.parse_braced_statement_items()),
            }
        } else {
            self.expect_semicolon();
            StmtKind::Namespace {
                namespace_name,
                body_items: None,
            }
        }
    }

    fn parse_use_kind(&mut self) -> Option<UseKind> {
        // `function` and `const` here are keywords, not names.
        if self.eat_kind(TokenKind::Function) {
            Some(UseKind::Function)
        } else if self.eat_kind(TokenKind::Const) {
            Some(UseKind::Const)
        } else {
            None
        }
    }

    fn parse_use_statement(&mut self) -> StmtKind {
        self.bump_token();
        let explicit_kind = self.parse_use_kind();
        let use_kind = explicit_kind.unwrap_or(UseKind::Normal);
        let mut use_items = Vec::new();
        loop {
            let prefix_name = self.parse_name("a name to import");
            if self.eat_kind(TokenKind::Backslash) {
                // Group use: `use App\{Foo, Bar as Baz, function helper};`
                self.expect_kind(TokenKind::LBrace, "'{'");
                if self.is_at_kind(TokenKind::RBrace) {
                    self.report_expected("a name to import");
                }
                while !self.is_at_kind(TokenKind::RBrace) && !self.is_at_kind(TokenKind::Eof) {
                    // Per-item kinds only when the group has none itself.
                    let item_start = self.get_current_token();
                    let item_kind = match self.parse_use_kind() {
                        Some(group_kind) if explicit_kind.is_some() => {
                            let found_text = self.describe_token(item_start);
                            self.report_error(item_start.source_span, format!("syntax error: unexpected {found_text} in a 'use function' or 'use const' group"));
                            group_kind
                        }
                        Some(item_use_kind) => item_use_kind,
                        None => use_kind,
                    };
                    if !matches!(
                        self.peek_kind(),
                        TokenKind::Identifier | TokenKind::QualifiedName
                    ) {
                        self.report_expected("a relative name inside the group");
                    }
                    let part_name = self.parse_name("a name to import");
                    let mut joined_text = prefix_name.name_text.0.clone();
                    joined_text.push(b'\\');
                    joined_text.extend_from_slice(&part_name.name_text.0);
                    let imported_name = NameNode {
                        name_kind: if prefix_name.name_kind == NameKind::FullyQualified {
                            NameKind::FullyQualified
                        } else {
                            NameKind::Qualified
                        },
                        name_text: ByteString(joined_text),
                        source_span: part_name.source_span,
                    };
                    let alias_name = self
                        .eat_kind(TokenKind::As)
                        .then(|| self.parse_ident("an alias"));
                    use_items.push(UseItem {
                        imported_name,
                        alias_name,
                        use_kind: item_kind,
                    });
                    if !self.eat_kind(TokenKind::Comma) {
                        break;
                    }
                }
                self.expect_kind(TokenKind::RBrace, "'}'");
            } else {
                let alias_name = self
                    .eat_kind(TokenKind::As)
                    .then(|| self.parse_ident("an alias"));
                use_items.push(UseItem {
                    imported_name: prefix_name,
                    alias_name,
                    use_kind,
                });
            }
            if !self.eat_kind(TokenKind::Comma) {
                break;
            }
        }
        self.expect_semicolon();
        StmtKind::Use {
            use_kind,
            use_items,
        }
    }

    /// Whether the current `use`/`const`/`namespace`/`__halt_compiler`
    /// token starts the top-level-only statement (and not, say, a
    /// `namespace\f()` call, which the lexer already makes one token).
    fn check_top_level_only(&self) -> bool {
        match self.peek_kind() {
            TokenKind::Namespace => {
                matches!(
                    self.peek_kind_at(1),
                    TokenKind::Identifier | TokenKind::QualifiedName | TokenKind::LBrace
                ) || self.peek_kind_at(1).is_keyword()
            }
            _ => true,
        }
    }

    fn parse_const_statement(&mut self, attribute_items: Vec<AttributeNode>) -> StmtKind {
        self.bump_token();
        let const_items = self.parse_const_items(false);
        self.expect_semicolon();
        StmtKind::Const {
            attribute_items,
            const_items,
        }
    }
}

fn get_end_keyword(end_kind: TokenKind) -> &'static str {
    match end_kind {
        TokenKind::EndWhile => "endwhile",
        TokenKind::EndFor => "endfor",
        TokenKind::EndForeach => "endforeach",
        TokenKind::EndSwitch => "endswitch",
        TokenKind::EndDeclare => "enddeclare",
        TokenKind::EndIf => "endif",
        _ => "end",
    }
}
