//! Statements: control flow, declarations, namespaces and `use`.

use super::Parser;
use crate::ast::*;
use crate::token::TokenKind as T;
use crate::version::PhpVersion;

impl Parser<'_> {
    /// The whole file.
    pub(super) fn file(&mut self) -> Vec<Stmt> {
        let mut stmts = Vec::new();
        while !self.at(T::Eof) {
            if self.eat(T::CloseTag) {
                continue;
            }
            if self.at(T::RBrace) {
                let token = self.bump();
                self.error(token.span, "syntax error: unexpected '}'");
                continue;
            }
            stmts.push(self.statement());
        }
        stmts
    }

    /// Statements until one of `ends` (not consumed) or end of file.
    fn statements_until(&mut self, ends: &[T]) -> Vec<Stmt> {
        let mut stmts = Vec::new();
        while !self.at(T::Eof) && !ends.contains(&self.peek()) {
            if self.eat(T::CloseTag) {
                continue;
            }
            if self.at(T::RBrace) {
                // A stray `}` in alternative syntax: report and skip it.
                let token = self.bump();
                self.error(token.span, "syntax error: unexpected '}'");
                continue;
            }
            stmts.push(self.statement());
        }
        stmts
    }

    /// `{ statements }` as the body of a function, loop, `if`...
    pub(super) fn block(&mut self) -> Vec<Stmt> {
        self.body_depth += 1;
        let stmts = self.braced_statements();
        self.body_depth -= 1;
        stmts
    }

    fn braced_statements(&mut self) -> Vec<Stmt> {
        if !self.expect(T::LBrace, "'{'") {
            return Vec::new();
        }
        let stmts = self.statements_until(&[T::RBrace]);
        self.expect(T::RBrace, "'}'");
        stmts
    }

    /// Statements in a body: `const`, `use` and `namespace` not allowed.
    fn body_statements_until(&mut self, ends: &[T]) -> Vec<Stmt> {
        self.body_depth += 1;
        let stmts = self.statements_until(ends);
        self.body_depth -= 1;
        stmts
    }

    /// The body of `if`/`while`/`for`/...: a single statement, or with
    /// `alt_end` set, `: statements endX;` (alternative syntax).
    fn control_body(&mut self, alt_end: T) -> Vec<Stmt> {
        if self.eat(T::Colon) {
            let stmts = self.body_statements_until(&[alt_end]);
            self.expect(alt_end, &format!("'{}'", end_keyword(alt_end)));
            self.expect_semicolon();
            stmts
        } else {
            self.embedded_statement()
        }
    }

    /// One statement used as a body. A `{ }` block is flattened.
    fn embedded_statement(&mut self) -> Vec<Stmt> {
        self.body_depth += 1;
        let stmt = self.statement();
        self.body_depth -= 1;
        match stmt.kind {
            StmtKind::Block(stmts) => stmts,
            _ => vec![stmt],
        }
    }

    pub(super) fn statement(&mut self) -> Stmt {
        let start = self.start();
        if !self.enter() {
            return Stmt {
                kind: StmtKind::Error,
                span: self.span_from(start),
            };
        }
        let before = self.pos;
        let kind = super::grow_stack(|| self.statement_kind());
        self.leave();
        if self.pos == before {
            // Nothing was consumed: skip a token to guarantee progress.
            let token = self.bump();
            let found = self.describe(token);
            self.error(token.span, format!("syntax error: unexpected {found}"));
        }
        Stmt {
            kind,
            span: self.span_from(start),
        }
    }

    fn statement_kind(&mut self) -> StmtKind {
        match self.peek() {
            T::LBrace => StmtKind::Block(self.block()),
            T::Semicolon => {
                self.bump();
                StmtKind::Nop
            }
            T::InlineHtml => {
                let token = self.bump();
                StmtKind::InlineHtml(Bytes::from(self.text(token)))
            }
            T::OpenTagWithEcho => {
                self.bump();
                let exprs = self.expr_list();
                self.expect_semicolon();
                StmtKind::Echo(exprs)
            }
            T::Echo => {
                self.bump();
                let exprs = self.expr_list();
                self.expect_semicolon();
                StmtKind::Echo(exprs)
            }
            T::If => self.if_statement(),
            T::While => {
                self.bump();
                let cond = self.paren_expr();
                let body = self.control_body(T::EndWhile);
                StmtKind::While { cond, body }
            }
            T::Do => {
                self.bump();
                let body = self.embedded_statement();
                self.expect(T::While, "'while'");
                let cond = self.paren_expr();
                self.expect_semicolon();
                StmtKind::DoWhile { body, cond }
            }
            T::For => self.for_statement(),
            T::Foreach => self.foreach_statement(),
            T::Switch => self.switch_statement(),
            T::Try => self.try_statement(),
            T::Return => {
                self.bump();
                let value = self.optional_expr();
                self.expect_semicolon();
                StmtKind::Return(value)
            }
            T::Break | T::Continue => {
                let is_break = self.bump().kind == T::Break;
                let levels = self.optional_expr();
                self.expect_semicolon();
                if is_break {
                    StmtKind::Break(levels)
                } else {
                    StmtKind::Continue(levels)
                }
            }
            T::Global => {
                // Only simple variables: `global $a, $$b, ${'c'};`
                self.bump();
                let mut vars = Vec::new();
                loop {
                    if matches!(self.peek(), T::Variable | T::Dollar) {
                        vars.push(self.simple_variable());
                    } else {
                        self.error_expected("a variable");
                        break;
                    }
                    if !self.eat(T::Comma) {
                        break;
                    }
                }
                self.expect_semicolon();
                StmtKind::Global(vars)
            }
            T::Static if self.peek_at(1) == T::Variable => self.static_vars(),
            T::Unset => {
                self.bump();
                self.expect(T::LParen, "'('");
                let mut exprs = Vec::new();
                while !self.at(T::RParen) && !self.at(T::Eof) {
                    let expr = self.expr();
                    if !matches!(
                        expr.kind,
                        ExprKind::Variable(_)
                            | ExprKind::VariableVariable(_)
                            | ExprKind::ArrayDim { .. }
                            | ExprKind::PropertyFetch { .. }
                            | ExprKind::StaticPropertyFetch { .. }
                            | ExprKind::Error
                    ) {
                        self.error(expr.span, "syntax error: unset() can only remove variables, array elements and properties");
                    }
                    exprs.push(expr);
                    if !self.eat(T::Comma) {
                        break;
                    }
                }
                self.expect(T::RParen, "')'");
                self.expect_semicolon();
                StmtKind::Unset(exprs)
            }
            T::Goto => {
                self.bump();
                let label = self.ident("a label name");
                self.expect_semicolon();
                StmtKind::Goto(label)
            }
            T::Identifier if self.peek_at(1) == T::Colon => {
                let token = self.bump();
                self.bump();
                StmtKind::Label(self.ident_from(token))
            }
            T::Declare => self.declare_statement(),
            T::Namespace
                if matches!(
                    self.peek_at(1),
                    T::Identifier | T::QualifiedName | T::LBrace
                ) || self.peek_at(1).is_keyword() =>
            {
                self.namespace_statement()
            }
            T::Use | T::Const | T::Namespace | T::HaltCompiler
                if self.body_depth > 0 && self.top_level_only_here() =>
            {
                let token = self.bump();
                let found = self.describe(token);
                self.error(token.span, format!("syntax error: unexpected {found}; it is only allowed at the top level of a file"));
                self.recover_to_statement_end();
                StmtKind::Error
            }
            T::Use => self.use_statement(),
            T::Const => self.const_statement(Vec::new()),
            T::VoidCast => {
                // PHP 8.5: `(void) expr;` is a statement.
                self.void_ok = true;
                let expr = self.expr();
                self.expect_semicolon();
                StmtKind::Expr(expr)
            }
            T::Function if self.is_function_declaration() => {
                let doc = self.doc_comment();
                StmtKind::Function(Box::new(self.function_declaration(Vec::new(), doc)))
            }
            T::Abstract | T::Final | T::Readonly | T::Class | T::Interface | T::Trait | T::Enum
                if self.is_class_declaration() =>
            {
                let doc = self.doc_comment();
                StmtKind::Class(Box::new(self.class_declaration(Vec::new(), doc)))
            }
            T::AttributeStart => self.attributed_statement(),
            T::HaltCompiler => {
                self.bump();
                self.expect(T::LParen, "'('");
                self.expect(T::RParen, "')'");
                let data_offset = self.tok().span.start;
                if !(self.eat(T::Semicolon) || self.eat(T::CloseTag)) {
                    self.error_expected("';'");
                }
                let data_offset = if self.at(T::InlineHtml) {
                    self.start()
                } else {
                    data_offset.max(self.prev_end)
                };
                // Everything after this is raw data, not code.
                self.pos = self.tokens.len() - 1;
                StmtKind::HaltCompiler { data_offset }
            }
            _ => {
                let expr = self.expr();
                if matches!(expr.kind, ExprKind::Error) {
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
        match self.peek_at(1) {
            T::Identifier | T::Readonly => true,
            T::Amp => matches!(self.peek_at(2), T::Identifier | T::Readonly),
            // `function list()` etc. is not valid for functions; PHP reports it.
            _ => false,
        }
    }

    /// `abstract class`, `final readonly class`, `enum X`... but not
    /// `readonly function` or an expression.
    fn is_class_declaration(&self) -> bool {
        let mut i = 0;
        while matches!(self.peek_at(i), T::Abstract | T::Final | T::Readonly) {
            i += 1;
        }
        matches!(
            self.peek_at(i),
            T::Class | T::Interface | T::Trait | T::Enum
        ) && (i > 0 || self.peek_at(i + 1) != T::LParen)
    }

    /// `#[Attr]` before a function, class or closure.
    fn attributed_statement(&mut self) -> StmtKind {
        let doc = self.doc_comment();
        let checkpoint = self.pos;
        let attributes = self.attributes();
        let doc = self.doc_comment().or(doc);
        if self.at(T::Function) && self.is_function_declaration() {
            return StmtKind::Function(Box::new(self.function_declaration(attributes, doc)));
        }
        if self.is_class_declaration() {
            return StmtKind::Class(Box::new(self.class_declaration(attributes, doc)));
        }
        if self.at(T::Const) {
            if self.body_depth > 0 {
                let token = self.tok();
                self.error(token.span, "syntax error: unexpected 'const'; it is only allowed at the top level of a file");
            } else if self.version < PhpVersion::Php85 {
                let span =
                    self.span_from(attributes.first().map_or(self.start(), |a| a.span.start));
                self.error(span, "attributes on constants require PHP 8.5");
            }
            return self.const_statement(attributes);
        }
        // An attributed closure or arrow function used as an expression.
        self.pos = checkpoint;
        self.prev_end = self.tokens[checkpoint.saturating_sub(1)].span.end;
        let expr = self.expr();
        self.expect_semicolon();
        StmtKind::Expr(expr)
    }

    pub(super) fn function_declaration(
        &mut self,
        attributes: Vec<Attribute>,
        doc_comment: Option<Bytes>,
    ) -> FunctionDecl {
        let start = self.start();
        self.expect(T::Function, "'function'");
        let by_ref = self.eat(T::Amp);
        let name = if self.at(T::Readonly) {
            let token = self.bump();
            self.ident_from(token)
        } else {
            self.ident("a function name")
        };
        let params = self.params();
        let return_type = self.optional_return_type();
        let body = Some(self.block());
        FunctionDecl {
            attributes,
            modifiers: Modifiers::default(),
            by_ref,
            name,
            params,
            return_type,
            body,
            doc_comment,
            span: self.span_from(start),
        }
    }

    fn if_statement(&mut self) -> StmtKind {
        self.bump();
        let cond = self.paren_expr();
        if self.eat(T::Colon) {
            // Alternative syntax: if (..): ... elseif (..): ... else: ... endif;
            let ends = [T::ElseIf, T::Else, T::EndIf];
            let then = self.statements_until(&ends);
            let mut elseifs = Vec::new();
            let mut else_ = None;
            while self.eat(T::ElseIf) {
                let cond = self.paren_expr();
                self.expect(T::Colon, "':'");
                elseifs.push((cond, self.statements_until(&ends)));
            }
            if self.eat(T::Else) {
                self.expect(T::Colon, "':'");
                else_ = Some(self.statements_until(&[T::EndIf]));
            }
            self.expect(T::EndIf, "'endif'");
            self.expect_semicolon();
            return StmtKind::If {
                cond,
                then,
                elseifs,
                else_,
            };
        }
        let then = self.embedded_statement();
        let mut elseifs = Vec::new();
        let mut else_ = None;
        loop {
            if self.eat(T::ElseIf) {
                let cond = self.paren_expr();
                elseifs.push((cond, self.embedded_statement()));
            } else if self.eat(T::Else) {
                else_ = Some(self.embedded_statement());
                break;
            } else {
                break;
            }
        }
        StmtKind::If {
            cond,
            then,
            elseifs,
            else_,
        }
    }

    fn for_statement(&mut self) -> StmtKind {
        self.bump();
        self.expect(T::LParen, "'('");
        let init = self.for_exprs(T::Semicolon);
        self.expect(T::Semicolon, "';'");
        let cond = self.for_exprs(T::Semicolon);
        // The last condition is the loop test, so it can't be discarded.
        if let Some(Expr {
            kind:
                ExprKind::Cast {
                    kind: CastKind::Void,
                    ..
                },
            span,
        }) = cond.last()
        {
            self.error(
                *span,
                "syntax error: a (void) cast cannot be the loop condition",
            );
        }
        self.expect(T::Semicolon, "';'");
        let step = self.for_exprs(T::RParen);
        self.expect(T::RParen, "')'");
        let body = self.control_body(T::EndFor);
        StmtKind::For {
            init,
            cond,
            step,
            body,
        }
    }

    fn for_exprs(&mut self, end: T) -> Vec<Expr> {
        let mut exprs = Vec::new();
        if self.at(end) {
            return exprs;
        }
        loop {
            self.void_ok = true;
            exprs.push(self.expr());
            if !self.eat(T::Comma) {
                return exprs;
            }
        }
    }

    fn foreach_statement(&mut self) -> StmtKind {
        self.bump();
        self.expect(T::LParen, "'('");
        let subject = self.expr();
        self.expect(T::As, "'as'");
        let mut by_ref = self.eat(T::Amp);
        self.bare_list_ok = true;
        let mut value = self.expr();
        let mut key = None;
        if self.eat(T::DoubleArrow) {
            if by_ref {
                self.error(value.span, "a foreach key cannot be taken by reference");
            }
            key = Some(value);
            by_ref = self.eat(T::Amp);
            self.bare_list_ok = true;
            value = self.expr();
        }
        self.expect(T::RParen, "')'");
        let body = self.control_body(T::EndForeach);
        StmtKind::Foreach {
            subject,
            key,
            value,
            by_ref,
            body,
        }
    }

    fn switch_statement(&mut self) -> StmtKind {
        self.bump();
        let subject = self.paren_expr();
        let alt = if self.eat(T::Colon) {
            true
        } else {
            self.expect(T::LBrace, "'{'");
            false
        };
        let end = if alt { T::EndSwitch } else { T::RBrace };
        self.eat(T::Semicolon);
        let mut cases = Vec::new();
        while !self.at(end) && !self.at(T::Eof) {
            let start = self.start();
            let cond = if self.eat(T::Case) {
                Some(self.expr())
            } else if self.eat(T::Default) {
                None
            } else {
                self.error_expected("'case' or 'default'");
                self.recover_to_statement_end();
                continue;
            };
            if !(self.eat(T::Colon) || self.eat(T::Semicolon)) {
                self.error_expected("':'");
            }
            let body = self.statements_until(&[T::Case, T::Default, end]);
            cases.push(SwitchCase {
                cond,
                body,
                span: self.span_from(start),
            });
        }
        if alt {
            self.expect(T::EndSwitch, "'endswitch'");
            self.expect_semicolon();
        } else {
            self.expect(T::RBrace, "'}'");
        }
        StmtKind::Switch { subject, cases }
    }

    fn try_statement(&mut self) -> StmtKind {
        self.bump();
        let body = self.block();
        let mut catches = Vec::new();
        while self.at(T::Catch) {
            let start = self.start();
            self.bump();
            self.expect(T::LParen, "'('");
            let mut types = vec![self.name("an exception class")];
            while self.eat(T::Pipe) {
                types.push(self.name("an exception class"));
            }
            let var = self
                .at(T::Variable)
                .then(|| self.variable_ident("a variable"));
            self.expect(T::RParen, "')'");
            let body = self.block();
            catches.push(Catch {
                types,
                var,
                body,
                span: self.span_from(start),
            });
        }
        let finally = self.eat(T::Finally).then(|| self.block());
        if catches.is_empty() && finally.is_none() {
            self.error_expected("'catch' or 'finally'");
        }
        StmtKind::Try {
            body,
            catches,
            finally,
        }
    }

    fn static_vars(&mut self) -> StmtKind {
        self.bump();
        let mut vars = Vec::new();
        loop {
            let name = self.variable_ident("a variable");
            let default = self.eat(T::Eq).then(|| self.expr());
            vars.push(StaticVar { name, default });
            if !self.eat(T::Comma) {
                break;
            }
        }
        self.expect_semicolon();
        StmtKind::StaticVars(vars)
    }

    fn declare_statement(&mut self) -> StmtKind {
        self.bump();
        self.expect(T::LParen, "'('");
        let mut directives = Vec::new();
        while !self.at(T::RParen) && !self.at(T::Eof) {
            let name = self.ident("a declare directive like strict_types");
            self.expect(T::Eq, "'='");
            directives.push((name, self.expr()));
            if !self.eat(T::Comma) {
                break;
            }
        }
        self.expect(T::RParen, "')'");
        let body = if self.at(T::LBrace) {
            Some(self.block())
        } else if self.eat(T::Colon) {
            let stmts = self.statements_until(&[T::EndDeclare]);
            self.expect(T::EndDeclare, "'enddeclare'");
            self.expect_semicolon();
            Some(stmts)
        } else {
            self.expect_semicolon();
            None
        };
        StmtKind::Declare { directives, body }
    }

    fn namespace_statement(&mut self) -> StmtKind {
        self.bump();
        // Keywords are valid namespace names: `namespace fn;`
        let name = (!self.at(T::LBrace)).then(|| {
            if self.peek().is_keyword() {
                let token = self.bump();
                Name {
                    kind: NameKind::Unqualified,
                    text: Bytes::from(self.text(token)),
                    span: token.span,
                }
            } else {
                self.name("a namespace name")
            }
        });
        if self.at(T::LBrace) {
            // A braced namespace body is still top level.
            StmtKind::Namespace {
                name,
                body: Some(self.braced_statements()),
            }
        } else {
            self.expect_semicolon();
            StmtKind::Namespace { name, body: None }
        }
    }

    fn use_kind(&mut self) -> Option<UseKind> {
        // `function` and `const` here are keywords, not names.
        if self.eat(T::Function) {
            Some(UseKind::Function)
        } else if self.eat(T::Const) {
            Some(UseKind::Const)
        } else {
            None
        }
    }

    fn use_statement(&mut self) -> StmtKind {
        self.bump();
        let explicit_kind = self.use_kind();
        let kind = explicit_kind.unwrap_or(UseKind::Normal);
        let mut items = Vec::new();
        loop {
            let prefix = self.name("a name to import");
            if self.eat(T::Backslash) {
                // Group use: `use App\{Foo, Bar as Baz, function helper};`
                self.expect(T::LBrace, "'{'");
                if self.at(T::RBrace) {
                    self.error_expected("a name to import");
                }
                while !self.at(T::RBrace) && !self.at(T::Eof) {
                    // Per-item kinds only when the group has none itself.
                    let item_start = self.tok();
                    let item_kind = match self.use_kind() {
                        Some(k) if explicit_kind.is_some() => {
                            let found = self.describe(item_start);
                            self.error(item_start.span, format!("syntax error: unexpected {found} in a 'use function' or 'use const' group"));
                            k
                        }
                        Some(k) => k,
                        None => kind,
                    };
                    if !matches!(self.peek(), T::Identifier | T::QualifiedName) {
                        self.error_expected("a relative name inside the group");
                    }
                    let part = self.name("a name to import");
                    let mut text = prefix.text.0.clone();
                    text.push(b'\\');
                    text.extend_from_slice(&part.text.0);
                    let name = Name {
                        kind: if prefix.kind == NameKind::FullyQualified {
                            NameKind::FullyQualified
                        } else {
                            NameKind::Qualified
                        },
                        text: Bytes(text),
                        span: part.span,
                    };
                    let alias = self.eat(T::As).then(|| self.ident("an alias"));
                    items.push(UseItem {
                        name,
                        alias,
                        kind: item_kind,
                    });
                    if !self.eat(T::Comma) {
                        break;
                    }
                }
                self.expect(T::RBrace, "'}'");
            } else {
                let alias = self.eat(T::As).then(|| self.ident("an alias"));
                items.push(UseItem {
                    name: prefix,
                    alias,
                    kind,
                });
            }
            if !self.eat(T::Comma) {
                break;
            }
        }
        self.expect_semicolon();
        StmtKind::Use { kind, items }
    }

    /// Whether the current `use`/`const`/`namespace`/`__halt_compiler`
    /// token starts the top-level-only statement (and not, say, a
    /// `namespace\f()` call, which the lexer already makes one token).
    fn top_level_only_here(&self) -> bool {
        match self.peek() {
            T::Namespace => {
                matches!(
                    self.peek_at(1),
                    T::Identifier | T::QualifiedName | T::LBrace
                ) || self.peek_at(1).is_keyword()
            }
            _ => true,
        }
    }

    fn const_statement(&mut self, attributes: Vec<Attribute>) -> StmtKind {
        self.bump();
        let items = self.const_items(false);
        self.expect_semicolon();
        StmtKind::Const { attributes, items }
    }

    /// `A = 1, B = 2` (after `const`). Class constants may be named with
    /// keywords (`const LIST = 1`); top-level constants may not.
    pub(super) fn const_items(&mut self, keywords_allowed: bool) -> Vec<ConstItem> {
        let mut items = Vec::new();
        loop {
            let name = if keywords_allowed {
                self.ident_or_keyword("a constant name")
            } else {
                self.ident("a constant name")
            };
            self.expect(T::Eq, "'='");
            let value = self.expr();
            items.push(ConstItem { name, value });
            if !self.eat(T::Comma) {
                break;
            }
        }
        items
    }
}

fn end_keyword(kind: T) -> &'static str {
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
