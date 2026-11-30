//! Classes, interfaces, traits, enums and their members.

use super::Parser;
use crate::ast::*;
use crate::token::TokenKind as T;

impl Parser<'_> {
    /// `public`, `private(set)`, `static`, `abstract`, `final`, `readonly`,
    /// `var`, in any order.
    pub(super) fn modifiers(&mut self) -> Modifiers {
        let mut m = Modifiers::default();
        loop {
            let token = self.tok();
            let duplicate = match token.kind {
                T::Public | T::Protected | T::Private => {
                    let v = match token.kind {
                        T::Public => Visibility::Public,
                        T::Protected => Visibility::Protected,
                        _ => Visibility::Private,
                    };
                    m.visibility.replace(v).is_some()
                }
                T::PublicSet | T::ProtectedSet | T::PrivateSet => {
                    let v = match token.kind {
                        T::PublicSet => Visibility::Public,
                        T::ProtectedSet => Visibility::Protected,
                        _ => Visibility::Private,
                    };
                    m.set_visibility.replace(v).is_some()
                }
                T::Static => std::mem::replace(&mut m.is_static, true),
                T::Abstract => std::mem::replace(&mut m.is_abstract, true),
                T::Final => std::mem::replace(&mut m.is_final, true),
                T::Readonly => std::mem::replace(&mut m.is_readonly, true),
                T::Var => std::mem::replace(&mut m.is_var, true),
                _ => return m,
            };
            self.bump();
            if duplicate {
                let text = String::from_utf8_lossy(self.text(token)).into_owned();
                self.error(token.span, format!("duplicate modifier '{text}'"));
            }
        }
    }

    /// A named class, interface, trait or enum, after any attributes.
    pub(super) fn class_declaration(
        &mut self,
        attributes: Vec<Attribute>,
        doc_comment: Option<Bytes>,
    ) -> ClassDecl {
        let start = self.start();
        let modifiers = self.modifiers();
        let kind_token = self.bump();
        let kind = match kind_token.kind {
            T::Interface => ClassKind::Interface,
            T::Trait => ClassKind::Trait,
            T::Enum => ClassKind::Enum,
            _ => ClassKind::Class,
        };
        if kind != ClassKind::Class && !modifiers.is_empty() {
            let found = self.describe(kind_token);
            self.error(kind_token.span, format!("syntax error: unexpected {found}; 'abstract', 'final' and 'readonly' only apply to classes"));
        }
        let name = Some(self.ident("a name"));
        let enum_type = (kind == ClassKind::Enum && self.eat(T::Colon)).then(|| self.type_decl());
        let mut extends = Vec::new();
        if matches!(kind, ClassKind::Trait | ClassKind::Enum) && self.at(T::Extends) {
            self.error_expected("'{' (traits and enums cannot extend)");
        }
        if kind == ClassKind::Trait && self.at(T::Implements) {
            self.error_expected("'{' (traits cannot implement interfaces)");
        }
        if kind == ClassKind::Interface && self.at(T::Implements) {
            self.error_expected("'{' (interfaces use 'extends', not 'implements')");
        }
        if self.eat(T::Extends) {
            extends = if kind == ClassKind::Interface {
                self.name_list("an interface name")
            } else {
                vec![self.name("a class name")]
            };
        }
        let implements = if self.eat(T::Implements) {
            self.name_list("an interface name")
        } else {
            Vec::new()
        };
        let members = self.class_body();
        ClassDecl {
            attributes,
            kind,
            modifiers,
            name,
            enum_type,
            extends,
            implements,
            members,
            doc_comment,
            span: self.span_from(start),
        }
    }

    /// `new class(...) extends X implements Y { ... }`, after `new`.
    pub(super) fn anonymous_class(&mut self) -> (ClassDecl, Option<Args>) {
        let start = self.start();
        let attributes = self.attributes();
        let modifiers = self.modifiers();
        self.expect(T::Class, "'class'");
        let args = self.at(T::LParen).then(|| self.args());
        let extends = if self.eat(T::Extends) {
            vec![self.name("a class name")]
        } else {
            Vec::new()
        };
        let implements = if self.eat(T::Implements) {
            self.name_list("an interface name")
        } else {
            Vec::new()
        };
        let members = self.class_body();
        let decl = ClassDecl {
            attributes,
            kind: ClassKind::Class,
            modifiers,
            name: None,
            enum_type: None,
            extends,
            implements,
            members,
            doc_comment: None,
            span: self.span_from(start),
        };
        (decl, args)
    }

    fn class_body(&mut self) -> Vec<ClassMember> {
        let mut members = Vec::new();
        if !self.expect(T::LBrace, "'{' to start the class body") {
            return members;
        }
        while !self.at(T::RBrace) && !self.at(T::Eof) {
            let before = self.pos;
            if let Some(member) = self.class_member() {
                members.push(member);
            }
            if self.pos == before {
                let token = self.bump();
                let found = self.describe(token);
                self.error(
                    token.span,
                    format!("syntax error: unexpected {found} in class body"),
                );
            }
        }
        self.expect(T::RBrace, "'}' to end the class body");
        members
    }

    fn class_member(&mut self) -> Option<ClassMember> {
        let start = self.start();
        let doc = self.doc_comment();
        let attributes = self.attributes();
        let doc = self.doc_comment().or(doc);

        if self.at(T::Use) {
            return Some(self.trait_use());
        }
        if self.eat(T::Case) {
            let name = self.ident_or_keyword("an enum case name");
            let value = self.eat(T::Eq).then(|| self.expr());
            self.expect_semicolon();
            return Some(ClassMember::EnumCase {
                attributes,
                name,
                value,
                span: self.span_from(start),
            });
        }

        let modifiers = self.modifiers();
        match self.peek() {
            T::Const => {
                self.bump();
                // `const NAME = ...` or typed `const int NAME = ...` (PHP 8.3).
                let untyped = (self.at(T::Identifier) || self.peek().is_keyword())
                    && self.peek_at(1) == T::Eq;
                // Like return types, class constant types may use `static`.
                let ty = (!untyped).then(|| self.type_decl_any());
                let items = self.const_items(true);
                self.expect_semicolon();
                Some(ClassMember::Const {
                    attributes,
                    modifiers,
                    ty,
                    items,
                    span: self.span_from(start),
                })
            }
            T::Function => {
                self.bump();
                let by_ref = self.eat(T::Amp);
                let name = self.ident_or_keyword("a method name");
                let params = self.params();
                let return_type = self.optional_return_type();
                let body = if self.at(T::LBrace) {
                    Some(self.block())
                } else {
                    self.expect_semicolon();
                    None
                };
                Some(ClassMember::Method(Box::new(FunctionDecl {
                    attributes,
                    modifiers,
                    by_ref,
                    name,
                    params,
                    return_type,
                    body,
                    doc_comment: doc,
                    span: self.span_from(start),
                })))
            }
            T::Variable => Some(self.property(attributes, modifiers, None, doc, start)),
            _ if self.at_type_start() => {
                let ty = self.type_decl();
                Some(self.property(attributes, modifiers, Some(ty), doc, start))
            }
            _ => {
                self.error_expected("a class member (property, method, constant or 'use')");
                self.recover_to_statement_end();
                None
            }
        }
    }

    fn property(
        &mut self,
        attributes: Vec<Attribute>,
        modifiers: Modifiers,
        ty: Option<Type>,
        doc_comment: Option<Bytes>,
        start: u32,
    ) -> ClassMember {
        let mut items = Vec::new();
        let has_hooks = loop {
            let name = self.variable_ident("a property name like $value");
            let default = self.eat(T::Eq).then(|| self.expr());
            let hooks = if self.at(T::LBrace) {
                self.property_hooks()
            } else {
                Vec::new()
            };
            let has_hooks = !hooks.is_empty();
            items.push(PropertyItem {
                name,
                default,
                hooks,
            });
            if has_hooks || !self.eat(T::Comma) {
                break has_hooks;
            }
        };
        if !has_hooks {
            self.expect_semicolon();
        }
        ClassMember::Property {
            attributes,
            modifiers,
            ty,
            items,
            doc_comment,
            span: self.span_from(start),
        }
    }

    /// PHP 8.4 property hooks: `{ get => ...; set(string $v) { ... } }`
    pub(super) fn property_hooks(&mut self) -> Vec<PropertyHook> {
        let mut hooks = Vec::new();
        self.expect(T::LBrace, "'{'");
        while !self.at(T::RBrace) && !self.at(T::Eof) {
            let start = self.start();
            let before = self.pos;
            let attributes = self.attributes();
            let modifiers = self.modifiers();
            let by_ref = self.eat(T::Amp);
            let name = self.ident_or_keyword("'get' or 'set'");
            let params = self.at(T::LParen).then(|| self.params());
            let body = if self.eat(T::DoubleArrow) {
                let expr = self.expr();
                self.expect_semicolon();
                HookBody::Expr(expr)
            } else if self.at(T::LBrace) {
                HookBody::Block(self.block())
            } else {
                self.expect_semicolon();
                HookBody::Abstract
            };
            hooks.push(PropertyHook {
                attributes,
                modifiers,
                by_ref,
                name,
                params,
                body,
                span: self.span_from(start),
            });
            if self.pos == before {
                self.bump();
            }
        }
        self.expect(T::RBrace, "'}' to end the property hooks");
        hooks
    }

    /// `use A, B;` or `use A, B { A::x insteadof B; B::x as y; }`
    fn trait_use(&mut self) -> ClassMember {
        let start = self.start();
        self.bump();
        let traits = self.name_list("a trait name");
        let mut adaptations = Vec::new();
        if self.eat(T::LBrace) {
            while !self.at(T::RBrace) && !self.at(T::Eof) {
                let before = self.pos;
                let trait_name = (self.at_name() && self.peek_at(1) == T::DoubleColon).then(|| {
                    let name = self.name("a trait name");
                    self.bump();
                    name
                });
                let method = self.ident_or_keyword("a method name");
                if self.eat(T::InsteadOf) {
                    let insteadof = self.name_list("a trait name");
                    match trait_name {
                        Some(trait_name) => adaptations.push(TraitAdaptation::Precedence {
                            trait_name,
                            method,
                            insteadof,
                        }),
                        None => self.error(method.span, "'insteadof' needs Trait::method"),
                    }
                } else if self.expect(T::As, "'as' or 'insteadof'") {
                    let visibility = match self.peek() {
                        T::Public => Some(Visibility::Public),
                        T::Protected => Some(Visibility::Protected),
                        T::Private => Some(Visibility::Private),
                        _ => None,
                    };
                    if visibility.is_some() {
                        self.bump();
                    }
                    let alias = (self.at(T::Identifier) || self.peek().is_keyword())
                        .then(|| self.ident_or_keyword("an alias"));
                    adaptations.push(TraitAdaptation::Alias {
                        trait_name,
                        method,
                        visibility,
                        alias,
                    });
                }
                self.expect_semicolon();
                if self.pos == before {
                    self.bump();
                }
            }
            self.expect(T::RBrace, "'}'");
        } else {
            self.expect_semicolon();
        }
        ClassMember::TraitUse {
            traits,
            adaptations,
            span: self.span_from(start),
        }
    }
}
