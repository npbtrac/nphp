//! Statements: control flow, declarations, namespaces and `use`.

use super::PhpParser;
use crate::php_token::TokenKind as T;
use crate::syntax_tree::*;

impl PhpParser<'_> {
    /// The whole file.
    pub(super) fn parse_top_level_items(&mut self) -> Vec<StmtNode> {
        let mut stmts = Vec::new();
        while !self.is_at_kind(T::Eof) {
            if self.eat_kind(T::CloseTag) {
                continue;
            }
            if self.is_at_kind(T::RBrace) {
                let token = self.bump_token();
                self.report_error(token.source_span, "syntax error: unexpected '}'");
                continue;
            }
            stmts.push(self.parse_statement());
        }
        stmts
    }

    /// Statements until one of `ends` (not consumed) or end of file.
    fn parse_statement_items_until(&mut self, ends: &[T]) -> Vec<StmtNode> {
        let mut stmts = Vec::new();
        while !self.is_at_kind(T::Eof) && !ends.contains(&self.peek_kind()) {
            if self.eat_kind(T::CloseTag) {
                continue;
            }
            if self.is_at_kind(T::RBrace) {
                // A stray `}` in alternative syntax: report and skip it.
                let token = self.bump_token();
                self.report_error(token.source_span, "syntax error: unexpected '}'");
                continue;
            }
            stmts.push(self.parse_statement());
        }
        stmts
    }

    /// `{ statements }` as the body of a function, loop, `if`...
    pub(super) fn parse_block(&mut self) -> Vec<StmtNode> {
        self.body_depth += 1;
        let stmts = self.parse_braced_statement_items();
        self.body_depth -= 1;
        stmts
    }

    fn parse_braced_statement_items(&mut self) -> Vec<StmtNode> {
        if !self.expect_kind(T::LBrace, "'{'") {
            return Vec::new();
        }
        let stmts = self.parse_statement_items_until(&[T::RBrace]);
        self.expect_kind(T::RBrace, "'}'");
        stmts
    }

    /// Statements in a body: `const`, `use` and `namespace` not allowed.
    fn parse_body_statement_items_until(&mut self, ends: &[T]) -> Vec<StmtNode> {
        self.body_depth += 1;
        let stmts = self.parse_statement_items_until(ends);
        self.body_depth -= 1;
        stmts
    }

    /// The body of `if`/`while`/`for`/...: a single statement, or with
    /// `alt_end` set, `: statements endX;` (alternative syntax).
    fn parse_control_body(&mut self, alt_end: T) -> Vec<StmtNode> {
        if self.eat_kind(T::Colon) {
            let stmts = self.parse_body_statement_items_until(&[alt_end]);
            self.expect_kind(alt_end, &format!("'{}'", get_end_keyword(alt_end)));
            self.expect_semicolon();
            stmts
        } else {
            self.parse_embedded_statement()
        }
    }

    /// One statement used as a body. A `{ }` block is flattened.
    fn parse_embedded_statement(&mut self) -> Vec<StmtNode> {
        self.body_depth += 1;
        let stmt = self.parse_statement();
        self.body_depth -= 1;
        match stmt.stmt_kind {
            StmtKind::Block(stmts) => stmts,
            _ => vec![stmt],
        }
    }

    pub(super) fn parse_statement(&mut self) -> StmtNode {
        let start = self.get_start_offset();
        if !self.enter_nesting() {
            return StmtNode {
                stmt_kind: StmtKind::Error,
                source_span: self.make_span_from(start),
            };
        }
        let before = self.token_index;
        let kind = super::grow_stack(|| self.parse_statement_kind());
        self.leave_nesting();
        if self.token_index == before {
            // Nothing was consumed: skip a token to guarantee progress.
            let token = self.bump_token();
            let found = self.describe_token(token);
            self.report_error(
                token.source_span,
                format!("syntax error: unexpected {found}"),
            );
        }
        StmtNode {
            stmt_kind: kind,
            source_span: self.make_span_from(start),
        }
    }

    fn parse_statement_kind(&mut self) -> StmtKind {
        match self.peek_kind() {
            T::LBrace => StmtKind::Block(self.parse_block()),
            T::Semicolon => {
                self.bump_token();
                StmtKind::Nop
            }
            T::InlineHtml => {
                let token = self.bump_token();
                StmtKind::InlineHtml(ByteString::from(self.get_token_text(token)))
            }
            T::OpenTagWithEcho => {
                self.bump_token();
                let exprs = self.parse_expr_items();
                self.expect_semicolon();
                StmtKind::Echo(exprs)
            }
            T::Echo => {
                self.bump_token();
                let exprs = self.parse_expr_items();
                self.expect_semicolon();
                StmtKind::Echo(exprs)
            }
            T::If => self.parse_if_statement(),
            T::While => {
                self.bump_token();
                let cond = self.parse_paren_expr();
                let body = self.parse_control_body(T::EndWhile);
                StmtKind::While {
                    condition_expr: cond,
                    body_items: body,
                }
            }
            T::Do => {
                self.bump_token();
                let body = self.parse_embedded_statement();
                self.expect_kind(T::While, "'while'");
                let cond = self.parse_paren_expr();
                self.expect_semicolon();
                StmtKind::DoWhile {
                    body_items: body,
                    condition_expr: cond,
                }
            }
            T::For => self.parse_for_statement(),
            T::Foreach => self.parse_foreach_statement(),
            T::Switch => self.parse_switch_statement(),
            T::Try => self.parse_try_statement(),
            T::Return => {
                self.bump_token();
                let value = self.parse_optional_expr();
                self.expect_semicolon();
                StmtKind::Return(value)
            }
            T::Break | T::Continue => {
                let is_break = self.bump_token().token_kind == T::Break;
                let levels = self.parse_optional_expr();
                self.expect_semicolon();
                if is_break {
                    StmtKind::Break(levels)
                } else {
                    StmtKind::Continue(levels)
                }
            }
            T::Global => {
                // Only simple variables: `global $a, $$b, ${'c'};`
                self.bump_token();
                let mut vars = Vec::new();
                loop {
                    if matches!(self.peek_kind(), T::Variable | T::Dollar) {
                        vars.push(self.parse_simple_variable());
                    } else {
                        self.report_expected("a variable");
                        break;
                    }
                    if !self.eat_kind(T::Comma) {
                        break;
                    }
                }
                self.expect_semicolon();
                StmtKind::Global(vars)
            }
            T::Static if self.peek_kind_at(1) == T::Variable => self.parse_static_var_items(),
            T::Unset => {
                self.bump_token();
                self.expect_kind(T::LParen, "'('");
                let mut exprs = Vec::new();
                while !self.is_at_kind(T::RParen) && !self.is_at_kind(T::Eof) {
                    let expr = self.parse_expr();
                    if !matches!(
                        expr.expr_kind,
                        ExprKind::Variable(_)
                            | ExprKind::VariableVariable(_)
                            | ExprKind::ArrayDim { .. }
                            | ExprKind::PropertyFetch { .. }
                            | ExprKind::StaticPropertyFetch { .. }
                            | ExprKind::Error
                    ) {
                        self.report_error(expr.source_span, "syntax error: unset() can only remove variables, array elements and properties");
                    }
                    exprs.push(expr);
                    if !self.eat_kind(T::Comma) {
                        break;
                    }
                }
                self.expect_kind(T::RParen, "')'");
                self.expect_semicolon();
                StmtKind::Unset(exprs)
            }
            T::Goto => {
                self.bump_token();
                let label = self.parse_ident("a label name");
                self.expect_semicolon();
                StmtKind::Goto(label)
            }
            T::Identifier if self.peek_kind_at(1) == T::Colon => {
                let token = self.bump_token();
                self.bump_token();
                StmtKind::Label(self.make_ident_from(token))
            }
            T::Declare => self.parse_declare_statement(),
            T::Namespace
                if matches!(
                    self.peek_kind_at(1),
                    T::Identifier | T::QualifiedName | T::LBrace
                ) || self.peek_kind_at(1).is_keyword() =>
            {
                self.parse_namespace_statement()
            }
            T::Use | T::Const | T::Namespace | T::HaltCompiler
                if self.body_depth > 0 && self.check_top_level_only() =>
            {
                let token = self.bump_token();
                let found = self.describe_token(token);
                self.report_error(token.source_span, format!("syntax error: unexpected {found}; it is only allowed at the top level of a file"));
                self.recover_to_statement_end();
                StmtKind::Error
            }
            T::Use => self.parse_use_statement(),
            T::Const => self.parse_const_statement(Vec::new()),
            T::VoidCast => {
                // PHP 8.5: `(void) expr;` is a statement.
                self.void_ok = true;
                let expr = self.parse_expr();
                self.expect_semicolon();
                StmtKind::Expr(expr)
            }
            T::Function if self.is_function_declaration() => {
                let doc = self.find_doc_comment();
                StmtKind::Function(Box::new(self.parse_function_declaration(Vec::new(), doc)))
            }
            T::Abstract | T::Final | T::Readonly | T::Class | T::Interface | T::Trait | T::Enum
                if self.is_class_declaration() =>
            {
                let doc = self.find_doc_comment();
                StmtKind::Class(Box::new(self.parse_class_declaration(Vec::new(), doc)))
            }
            T::AttributeStart => self.parse_attributed_statement(),
            T::HaltCompiler => {
                self.bump_token();
                self.expect_kind(T::LParen, "'('");
                self.expect_kind(T::RParen, "')'");
                let data_offset = self.get_current_token().source_span.start_offset;
                if !(self.eat_kind(T::Semicolon) || self.eat_kind(T::CloseTag)) {
                    self.report_expected("';'");
                }
                let data_offset = if self.is_at_kind(T::InlineHtml) {
                    self.get_start_offset()
                } else {
                    data_offset.max(self.prev_end)
                };
                // Everything after this is raw data, not code.
                self.token_index = self.token_items.len() - 1;
                StmtKind::HaltCompiler { data_offset }
            }
            _ => {
                let expr = self.parse_expr();
                if matches!(expr.expr_kind, ExprKind::Error) {
                    self.recover_to_statement_end();
                    return StmtKind::Error;
                }
                self.expect_semicolon();
                StmtKind::Expr(expr)
            }
        }
    }

    fn is_function_declaration(&self) -> bool {
        // `readonly` is the one keyword allowed as a function name.
        match self.peek_kind_at(1) {
            T::Identifier | T::Readonly => true,
            T::Amp => matches!(self.peek_kind_at(2), T::Identifier | T::Readonly),
            // `function list()` etc. is not valid for functions; PHP reports it.
            _ => false,
        }
    }

    /// `abstract class`, `final readonly class`, `enum X`... but not
    /// `readonly function` or an expression.
    fn is_class_declaration(&self) -> bool {
        let mut i = 0;
        while matches!(self.peek_kind_at(i), T::Abstract | T::Final | T::Readonly) {
            i += 1;
        }
        matches!(
            self.peek_kind_at(i),
            T::Class | T::Interface | T::Trait | T::Enum
        ) && (i > 0 || self.peek_kind_at(i + 1) != T::LParen)
    }

    /// `#[Attr]` before a function, class or closure.
    fn parse_attributed_statement(&mut self) -> StmtKind {
        let doc = self.find_doc_comment();
        let checkpoint = self.token_index;
        let attributes = self.parse_attribute_items();
        let doc = self.find_doc_comment().or(doc);
        if self.is_at_kind(T::Function) && self.is_function_declaration() {
            return StmtKind::Function(Box::new(self.parse_function_declaration(attributes, doc)));
        }
        if self.is_class_declaration() {
            return StmtKind::Class(Box::new(self.parse_class_declaration(attributes, doc)));
        }
        if self.is_at_kind(T::Const) {
            if self.body_depth > 0 {
                let token = self.get_current_token();
                self.report_error(token.source_span, "syntax error: unexpected 'const'; it is only allowed at the top level of a file");
            }
            return self.parse_const_statement(attributes);
        }
        // An attributed closure or arrow function used as an expression.
        self.token_index = checkpoint;
        self.prev_end = self.token_items[checkpoint.saturating_sub(1)]
            .source_span
            .end_offset;
        let expr = self.parse_expr();
        self.expect_semicolon();
        StmtKind::Expr(expr)
    }

    pub(super) fn parse_function_declaration(
        &mut self,
        attributes: Vec<AttributeNode>,
        doc_comment: Option<ByteString>,
    ) -> FunctionDecl {
        let start = self.get_start_offset();
        self.expect_kind(T::Function, "'function'");
        let by_ref = self.eat_kind(T::Amp);
        let name = if self.is_at_kind(T::Readonly) {
            let token = self.bump_token();
            self.make_ident_from(token)
        } else {
            self.parse_ident("a function name")
        };
        let params = self.parse_param_items();
        let return_type = self.parse_optional_return_type();
        let body = Some(self.parse_block());
        FunctionDecl {
            attribute_items: attributes,
            modifier_set: ModifierSet::default(),
            by_ref,
            function_name: name,
            param_items: params,
            return_type,
            body_items: body,
            doc_comment,
            source_span: self.make_span_from(start),
        }
    }

    fn parse_if_statement(&mut self) -> StmtKind {
        self.bump_token();
        let cond = self.parse_paren_expr();
        if self.eat_kind(T::Colon) {
            // Alternative syntax: if (..): ... elseif (..): ... else: ... endif;
            let ends = [T::ElseIf, T::Else, T::EndIf];
            let then = self.parse_statement_items_until(&ends);
            let mut elseifs = Vec::new();
            let mut else_ = None;
            while self.eat_kind(T::ElseIf) {
                let cond = self.parse_paren_expr();
                self.expect_kind(T::Colon, "':'");
                elseifs.push((cond, self.parse_statement_items_until(&ends)));
            }
            if self.eat_kind(T::Else) {
                self.expect_kind(T::Colon, "':'");
                else_ = Some(self.parse_statement_items_until(&[T::EndIf]));
            }
            self.expect_kind(T::EndIf, "'endif'");
            self.expect_semicolon();
            return StmtKind::If {
                condition_expr: cond,
                then_items: then,
                elseif_items: elseifs,
                else_items: else_,
            };
        }
        let then = self.parse_embedded_statement();
        let mut elseifs = Vec::new();
        let mut else_ = None;
        loop {
            if self.eat_kind(T::ElseIf) {
                let cond = self.parse_paren_expr();
                elseifs.push((cond, self.parse_embedded_statement()));
            } else if self.eat_kind(T::Else) {
                else_ = Some(self.parse_embedded_statement());
                break;
            } else {
                break;
            }
        }
        StmtKind::If {
            condition_expr: cond,
            then_items: then,
            elseif_items: elseifs,
            else_items: else_,
        }
    }

    fn parse_for_statement(&mut self) -> StmtKind {
        self.bump_token();
        self.expect_kind(T::LParen, "'('");
        let init = self.parse_for_expr_items(T::Semicolon);
        self.expect_kind(T::Semicolon, "';'");
        let cond = self.parse_for_expr_items(T::Semicolon);
        // The last condition is the loop test, so it can't be discarded.
        if let Some(ExprNode {
            expr_kind:
                ExprKind::Cast {
                    cast_kind: CastKind::Void,
                    ..
                },
            source_span: span,
        }) = cond.last()
        {
            self.report_error(
                *span,
                "syntax error: a (void) cast cannot be the loop condition",
            );
        }
        self.expect_kind(T::Semicolon, "';'");
        let step = self.parse_for_expr_items(T::RParen);
        self.expect_kind(T::RParen, "')'");
        let body = self.parse_control_body(T::EndFor);
        StmtKind::For {
            init_items: init,
            condition_items: cond,
            step_items: step,
            body_items: body,
        }
    }

    fn parse_for_expr_items(&mut self, end: T) -> Vec<ExprNode> {
        let mut exprs = Vec::new();
        if self.is_at_kind(end) {
            return exprs;
        }
        loop {
            self.void_ok = true;
            exprs.push(self.parse_expr());
            if !self.eat_kind(T::Comma) {
                return exprs;
            }
        }
    }

    fn parse_foreach_statement(&mut self) -> StmtKind {
        self.bump_token();
        self.expect_kind(T::LParen, "'('");
        let subject = self.parse_expr();
        self.expect_kind(T::As, "'as'");
        let mut by_ref = self.eat_kind(T::Amp);
        self.bare_list_ok = true;
        let mut value = self.parse_expr();
        let mut key = None;
        if self.eat_kind(T::DoubleArrow) {
            if by_ref {
                self.report_error(
                    value.source_span,
                    "a foreach key cannot be taken by reference",
                );
            }
            key = Some(value);
            by_ref = self.eat_kind(T::Amp);
            self.bare_list_ok = true;
            value = self.parse_expr();
        }
        self.expect_kind(T::RParen, "')'");
        let body = self.parse_control_body(T::EndForeach);
        StmtKind::Foreach {
            subject_expr: subject,
            key_expr: key,
            value_expr: value,
            by_ref,
            body_items: body,
        }
    }

    fn parse_switch_statement(&mut self) -> StmtKind {
        self.bump_token();
        let subject = self.parse_paren_expr();
        let alt = if self.eat_kind(T::Colon) {
            true
        } else {
            self.expect_kind(T::LBrace, "'{'");
            false
        };
        let end = if alt { T::EndSwitch } else { T::RBrace };
        self.eat_kind(T::Semicolon);
        let mut cases = Vec::new();
        while !self.is_at_kind(end) && !self.is_at_kind(T::Eof) {
            let start = self.get_start_offset();
            let cond = if self.eat_kind(T::Case) {
                Some(self.parse_expr())
            } else if self.eat_kind(T::Default) {
                None
            } else {
                self.report_expected("'case' or 'default'");
                self.recover_to_statement_end();
                continue;
            };
            if !(self.eat_kind(T::Colon) || self.eat_kind(T::Semicolon)) {
                self.report_expected("':'");
            }
            let body = self.parse_statement_items_until(&[T::Case, T::Default, end]);
            cases.push(SwitchCase {
                case_condition: cond,
                body_items: body,
                source_span: self.make_span_from(start),
            });
        }
        if alt {
            self.expect_kind(T::EndSwitch, "'endswitch'");
            self.expect_semicolon();
        } else {
            self.expect_kind(T::RBrace, "'}'");
        }
        StmtKind::Switch {
            subject_expr: subject,
            case_items: cases,
        }
    }

    fn parse_try_statement(&mut self) -> StmtKind {
        self.bump_token();
        let body = self.parse_block();
        let mut catches = Vec::new();
        while self.is_at_kind(T::Catch) {
            let start = self.get_start_offset();
            self.bump_token();
            self.expect_kind(T::LParen, "'('");
            let mut types = vec![self.parse_name("an exception class")];
            while self.eat_kind(T::Pipe) {
                types.push(self.parse_name("an exception class"));
            }
            let var = self
                .is_at_kind(T::Variable)
                .then(|| self.parse_variable_ident("a variable"));
            self.expect_kind(T::RParen, "')'");
            let body = self.parse_block();
            catches.push(CatchClause {
                type_items: types,
                var_name: var,
                body_items: body,
                source_span: self.make_span_from(start),
            });
        }
        let finally = self.eat_kind(T::Finally).then(|| self.parse_block());
        if catches.is_empty() && finally.is_none() {
            self.report_expected("'catch' or 'finally'");
        }
        StmtKind::Try {
            body_items: body,
            catch_items: catches,
            finally_items: finally,
        }
    }

    fn parse_static_var_items(&mut self) -> StmtKind {
        self.bump_token();
        let mut vars = Vec::new();
        loop {
            let name = self.parse_variable_ident("a variable");
            let default = self.eat_kind(T::Eq).then(|| self.parse_expr());
            vars.push(StaticVar {
                var_name: name,
                default_value: default,
            });
            if !self.eat_kind(T::Comma) {
                break;
            }
        }
        self.expect_semicolon();
        StmtKind::StaticVars(vars)
    }

    fn parse_declare_statement(&mut self) -> StmtKind {
        self.bump_token();
        self.expect_kind(T::LParen, "'('");
        let mut directives = Vec::new();
        while !self.is_at_kind(T::RParen) && !self.is_at_kind(T::Eof) {
            let name = self.parse_ident("a declare directive like strict_types");
            self.expect_kind(T::Eq, "'='");
            directives.push((name, self.parse_expr()));
            if !self.eat_kind(T::Comma) {
                break;
            }
        }
        self.expect_kind(T::RParen, "')'");
        let body = if self.is_at_kind(T::LBrace) {
            Some(self.parse_block())
        } else if self.eat_kind(T::Colon) {
            let stmts = self.parse_statement_items_until(&[T::EndDeclare]);
            self.expect_kind(T::EndDeclare, "'enddeclare'");
            self.expect_semicolon();
            Some(stmts)
        } else {
            self.expect_semicolon();
            None
        };
        StmtKind::Declare {
            directive_items: directives,
            body_items: body,
        }
    }

    fn parse_namespace_statement(&mut self) -> StmtKind {
        self.bump_token();
        // Keywords are valid namespace names: `namespace fn;`
        let name = (!self.is_at_kind(T::LBrace)).then(|| {
            if self.peek_kind().is_keyword() {
                let token = self.bump_token();
                NameNode {
                    name_kind: NameKind::Unqualified,
                    name_text: ByteString::from(self.get_token_text(token)),
                    source_span: token.source_span,
                }
            } else {
                self.parse_name("a namespace name")
            }
        });
        if self.is_at_kind(T::LBrace) {
            // A braced namespace body is still top level.
            StmtKind::Namespace {
                namespace_name: name,
                body_items: Some(self.parse_braced_statement_items()),
            }
        } else {
            self.expect_semicolon();
            StmtKind::Namespace {
                namespace_name: name,
                body_items: None,
            }
        }
    }

    fn parse_use_kind(&mut self) -> Option<UseKind> {
        // `function` and `const` here are keywords, not names.
        if self.eat_kind(T::Function) {
            Some(UseKind::Function)
        } else if self.eat_kind(T::Const) {
            Some(UseKind::Const)
        } else {
            None
        }
    }

    fn parse_use_statement(&mut self) -> StmtKind {
        self.bump_token();
        let explicit_kind = self.parse_use_kind();
        let kind = explicit_kind.unwrap_or(UseKind::Normal);
        let mut items = Vec::new();
        loop {
            let prefix = self.parse_name("a name to import");
            if self.eat_kind(T::Backslash) {
                // Group use: `use App\{Foo, Bar as Baz, function helper};`
                self.expect_kind(T::LBrace, "'{'");
                if self.is_at_kind(T::RBrace) {
                    self.report_expected("a name to import");
                }
                while !self.is_at_kind(T::RBrace) && !self.is_at_kind(T::Eof) {
                    // Per-item kinds only when the group has none itself.
                    let item_start = self.get_current_token();
                    let item_kind = match self.parse_use_kind() {
                        Some(k) if explicit_kind.is_some() => {
                            let found = self.describe_token(item_start);
                            self.report_error(item_start.source_span, format!("syntax error: unexpected {found} in a 'use function' or 'use const' group"));
                            k
                        }
                        Some(k) => k,
                        None => kind,
                    };
                    if !matches!(self.peek_kind(), T::Identifier | T::QualifiedName) {
                        self.report_expected("a relative name inside the group");
                    }
                    let part = self.parse_name("a name to import");
                    let mut text = prefix.name_text.0.clone();
                    text.push(b'\\');
                    text.extend_from_slice(&part.name_text.0);
                    let name = NameNode {
                        name_kind: if prefix.name_kind == NameKind::FullyQualified {
                            NameKind::FullyQualified
                        } else {
                            NameKind::Qualified
                        },
                        name_text: ByteString(text),
                        source_span: part.source_span,
                    };
                    let alias = self.eat_kind(T::As).then(|| self.parse_ident("an alias"));
                    items.push(UseItem {
                        imported_name: name,
                        alias_name: alias,
                        use_kind: item_kind,
                    });
                    if !self.eat_kind(T::Comma) {
                        break;
                    }
                }
                self.expect_kind(T::RBrace, "'}'");
            } else {
                let alias = self.eat_kind(T::As).then(|| self.parse_ident("an alias"));
                items.push(UseItem {
                    imported_name: prefix,
                    alias_name: alias,
                    use_kind: kind,
                });
            }
            if !self.eat_kind(T::Comma) {
                break;
            }
        }
        self.expect_semicolon();
        StmtKind::Use {
            use_kind: kind,
            use_items: items,
        }
    }

    /// Whether the current `use`/`const`/`namespace`/`__halt_compiler`
    /// token starts the top-level-only statement (and not, say, a
    /// `namespace\f()` call, which the lexer already makes one token).
    fn check_top_level_only(&self) -> bool {
        match self.peek_kind() {
            T::Namespace => {
                matches!(
                    self.peek_kind_at(1),
                    T::Identifier | T::QualifiedName | T::LBrace
                ) || self.peek_kind_at(1).is_keyword()
            }
            _ => true,
        }
    }

    fn parse_const_statement(&mut self, attributes: Vec<AttributeNode>) -> StmtKind {
        self.bump_token();
        let items = self.parse_const_items(false);
        self.expect_semicolon();
        StmtKind::Const {
            attribute_items: attributes,
            const_items: items,
        }
    }

    /// `A = 1, B = 2` (after `const`). Class constants may be named with
    /// keywords (`const LIST = 1`); top-level constants may not.
    pub(super) fn parse_const_items(&mut self, keywords_allowed: bool) -> Vec<ConstItem> {
        let mut items = Vec::new();
        loop {
            let name = if keywords_allowed {
                self.parse_ident_or_keyword("a constant name")
            } else {
                self.parse_ident("a constant name")
            };
            self.expect_kind(T::Eq, "'='");
            let value = self.parse_expr();
            items.push(ConstItem {
                const_name: name,
                value_expr: value,
            });
            if !self.eat_kind(T::Comma) {
                break;
            }
        }
        items
    }
}

fn get_end_keyword(kind: T) -> &'static str {
    match kind {
        T::EndWhile => "endwhile",
        T::EndFor => "endfor",
        T::EndForeach => "endforeach",
        T::EndSwitch => "endswitch",
        T::EndDeclare => "enddeclare",
        T::EndIf => "endif",
        _ => "end",
    }
}
