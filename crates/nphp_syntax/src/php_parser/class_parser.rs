//! Classes, interfaces, traits, enums and their members.

use super::PhpParser;
use crate::php_token::TokenKind as T;
use crate::syntax_tree::*;

impl PhpParser<'_> {
    /// `public`, `private(set)`, `static`, `abstract`, `final`, `readonly`,
    /// `var`, in any order.
    pub(super) fn parse_modifier_set(&mut self) -> ModifierSet {
        let mut m = ModifierSet::default();
        loop {
            let token = self.get_current_token();
            let duplicate = match token.token_kind {
                T::Public | T::Protected | T::Private => {
                    let v = match token.token_kind {
                        T::Public => MemberVisibility::Public,
                        T::Protected => MemberVisibility::Protected,
                        _ => MemberVisibility::Private,
                    };
                    m.access_visibility.replace(v).is_some()
                }
                T::PublicSet | T::ProtectedSet | T::PrivateSet => {
                    let v = match token.token_kind {
                        T::PublicSet => MemberVisibility::Public,
                        T::ProtectedSet => MemberVisibility::Protected,
                        _ => MemberVisibility::Private,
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
            self.bump_token();
            if duplicate {
                let text = String::from_utf8_lossy(self.get_token_text(token)).into_owned();
                self.report_error(token.source_span, format!("duplicate modifier '{text}'"));
            }
        }
    }

    /// A named class, interface, trait or enum, after any attributes.
    pub(super) fn parse_class_declaration(
        &mut self,
        attributes: Vec<AttributeNode>,
        doc_comment: Option<ByteString>,
    ) -> ClassDecl {
        let start = self.get_start_offset();
        let modifiers = self.parse_modifier_set();
        let kind_token = self.bump_token();
        let kind = match kind_token.token_kind {
            T::Interface => ClassKind::Interface,
            T::Trait => ClassKind::Trait,
            T::Enum => ClassKind::Enum,
            _ => ClassKind::Class,
        };
        if kind != ClassKind::Class && !modifiers.is_empty() {
            let found = self.describe_token(kind_token);
            self.report_error(kind_token.source_span, format!("syntax error: unexpected {found}; 'abstract', 'final' and 'readonly' only apply to classes"));
        }
        let name = Some(self.parse_ident("a name"));
        let enum_type =
            (kind == ClassKind::Enum && self.eat_kind(T::Colon)).then(|| self.parse_type_decl());
        let mut extends = Vec::new();
        if matches!(kind, ClassKind::Trait | ClassKind::Enum) && self.is_at_kind(T::Extends) {
            self.report_expected("'{' (traits and enums cannot extend)");
        }
        if kind == ClassKind::Trait && self.is_at_kind(T::Implements) {
            self.report_expected("'{' (traits cannot implement interfaces)");
        }
        if kind == ClassKind::Interface && self.is_at_kind(T::Implements) {
            self.report_expected("'{' (interfaces use 'extends', not 'implements')");
        }
        if self.eat_kind(T::Extends) {
            extends = if kind == ClassKind::Interface {
                self.parse_name_items("an interface name")
            } else {
                vec![self.parse_name("a class name")]
            };
        }
        let implements = if self.eat_kind(T::Implements) {
            self.parse_name_items("an interface name")
        } else {
            Vec::new()
        };
        let members = self.parse_class_body();
        ClassDecl {
            attribute_items: attributes,
            class_kind: kind,
            modifier_set: modifiers,
            class_name: name,
            enum_type,
            parent_name_items: extends,
            interface_name_items: implements,
            member_items: members,
            doc_comment,
            source_span: self.make_span_from(start),
        }
    }

    /// `new class(...) extends X implements Y { ... }`, after `new`.
    pub(super) fn parse_anonymous_class(&mut self) -> (ClassDecl, Option<ArgItemList>) {
        let start = self.get_start_offset();
        let attributes = self.parse_attribute_items();
        let modifiers = self.parse_modifier_set();
        self.expect_kind(T::Class, "'class'");
        let args = self
            .is_at_kind(T::LParen)
            .then(|| self.parse_arg_item_list());
        let extends = if self.eat_kind(T::Extends) {
            vec![self.parse_name("a class name")]
        } else {
            Vec::new()
        };
        let implements = if self.eat_kind(T::Implements) {
            self.parse_name_items("an interface name")
        } else {
            Vec::new()
        };
        let members = self.parse_class_body();
        let decl = ClassDecl {
            attribute_items: attributes,
            class_kind: ClassKind::Class,
            modifier_set: modifiers,
            class_name: None,
            enum_type: None,
            parent_name_items: extends,
            interface_name_items: implements,
            member_items: members,
            doc_comment: None,
            source_span: self.make_span_from(start),
        };
        (decl, args)
    }

    fn parse_class_body(&mut self) -> Vec<ClassMember> {
        let mut members = Vec::new();
        if !self.expect_kind(T::LBrace, "'{' to start the class body") {
            return members;
        }
        while !self.is_at_kind(T::RBrace) && !self.is_at_kind(T::Eof) {
            let before = self.token_index;
            if let Some(member) = self.parse_class_member() {
                members.push(member);
            }
            if self.token_index == before {
                let token = self.bump_token();
                let found = self.describe_token(token);
                self.report_error(
                    token.source_span,
                    format!("syntax error: unexpected {found} in class body"),
                );
            }
        }
        self.expect_kind(T::RBrace, "'}' to end the class body");
        members
    }

    fn parse_class_member(&mut self) -> Option<ClassMember> {
        let start = self.get_start_offset();
        let doc = self.find_doc_comment();
        let attributes = self.parse_attribute_items();
        let doc = self.find_doc_comment().or(doc);

        if self.is_at_kind(T::Use) {
            return Some(self.parse_trait_use());
        }
        if self.eat_kind(T::Case) {
            let name = self.parse_ident_or_keyword("an enum case name");
            let value = self.eat_kind(T::Eq).then(|| self.parse_expr());
            self.expect_semicolon();
            return Some(ClassMember::EnumCase {
                attribute_items: attributes,
                case_name: name,
                value_expr: value,
                source_span: self.make_span_from(start),
            });
        }

        let modifiers = self.parse_modifier_set();
        match self.peek_kind() {
            T::Const => {
                self.bump_token();
                // `const NAME = ...` or typed `const int NAME = ...` (PHP 8.3).
                let untyped = (self.is_at_kind(T::Identifier) || self.peek_kind().is_keyword())
                    && self.peek_kind_at(1) == T::Eq;
                // Like return types, class constant types may use `static`.
                let ty = (!untyped).then(|| self.parse_any_type_decl());
                let items = self.parse_const_items(true);
                self.expect_semicolon();
                Some(ClassMember::Const {
                    attribute_items: attributes,
                    modifier_set: modifiers,
                    const_type: ty,
                    const_items: items,
                    source_span: self.make_span_from(start),
                })
            }
            T::Function => {
                self.bump_token();
                let by_ref = self.eat_kind(T::Amp);
                let name = self.parse_ident_or_keyword("a method name");
                let params = self.parse_param_items();
                let return_type = self.parse_optional_return_type();
                let body = if self.is_at_kind(T::LBrace) {
                    Some(self.parse_block())
                } else {
                    self.expect_semicolon();
                    None
                };
                Some(ClassMember::Method(Box::new(FunctionDecl {
                    attribute_items: attributes,
                    modifier_set: modifiers,
                    by_ref,
                    function_name: name,
                    param_items: params,
                    return_type,
                    body_items: body,
                    doc_comment: doc,
                    source_span: self.make_span_from(start),
                })))
            }
            T::Variable => Some(self.parse_property(attributes, modifiers, None, doc, start)),
            _ if self.is_at_type_start() => {
                let ty = self.parse_type_decl();
                Some(self.parse_property(attributes, modifiers, Some(ty), doc, start))
            }
            _ => {
                self.report_expected("a class member (property, method, constant or 'use')");
                self.recover_to_statement_end();
                None
            }
        }
    }

    fn parse_property(
        &mut self,
        attributes: Vec<AttributeNode>,
        modifiers: ModifierSet,
        ty: Option<TypeNode>,
        doc_comment: Option<ByteString>,
        start: u32,
    ) -> ClassMember {
        let mut items = Vec::new();
        let has_hooks = loop {
            let name = self.parse_variable_ident("a property name like $value");
            let default = self.eat_kind(T::Eq).then(|| self.parse_expr());
            let hooks = if self.is_at_kind(T::LBrace) {
                self.parse_property_hook_items()
            } else {
                Vec::new()
            };
            let has_hooks = !hooks.is_empty();
            items.push(PropertyItem {
                property_name: name,
                default_value: default,
                hook_items: hooks,
            });
            if has_hooks || !self.eat_kind(T::Comma) {
                break has_hooks;
            }
        };
        if !has_hooks {
            self.expect_semicolon();
        }
        ClassMember::Property {
            attribute_items: attributes,
            modifier_set: modifiers,
            property_type: ty,
            property_items: items,
            doc_comment,
            source_span: self.make_span_from(start),
        }
    }

    /// PHP 8.4 property hooks: `{ get => ...; set(string $v) { ... } }`
    pub(super) fn parse_property_hook_items(&mut self) -> Vec<PropertyHook> {
        let mut hooks = Vec::new();
        self.expect_kind(T::LBrace, "'{'");
        while !self.is_at_kind(T::RBrace) && !self.is_at_kind(T::Eof) {
            let start = self.get_start_offset();
            let before = self.token_index;
            let attributes = self.parse_attribute_items();
            let modifiers = self.parse_modifier_set();
            let by_ref = self.eat_kind(T::Amp);
            let name = self.parse_ident_or_keyword("'get' or 'set'");
            let params = self.is_at_kind(T::LParen).then(|| self.parse_param_items());
            let body = if self.eat_kind(T::DoubleArrow) {
                let expr = self.parse_expr();
                self.expect_semicolon();
                HookBody::Expr(expr)
            } else if self.is_at_kind(T::LBrace) {
                HookBody::Block(self.parse_block())
            } else {
                self.expect_semicolon();
                HookBody::Abstract
            };
            hooks.push(PropertyHook {
                attribute_items: attributes,
                modifier_set: modifiers,
                by_ref,
                hook_name: name,
                param_items: params,
                hook_body: body,
                source_span: self.make_span_from(start),
            });
            if self.token_index == before {
                self.bump_token();
            }
        }
        self.expect_kind(T::RBrace, "'}' to end the property hooks");
        hooks
    }

    /// `use A, B;` or `use A, B { A::x insteadof B; B::x as y; }`
    fn parse_trait_use(&mut self) -> ClassMember {
        let start = self.get_start_offset();
        self.bump_token();
        let traits = self.parse_name_items("a trait name");
        let mut adaptations = Vec::new();
        if self.eat_kind(T::LBrace) {
            while !self.is_at_kind(T::RBrace) && !self.is_at_kind(T::Eof) {
                let before = self.token_index;
                let trait_name = (self.is_at_name() && self.peek_kind_at(1) == T::DoubleColon)
                    .then(|| {
                        let name = self.parse_name("a trait name");
                        self.bump_token();
                        name
                    });
                let method = self.parse_ident_or_keyword("a method name");
                if self.eat_kind(T::InsteadOf) {
                    let insteadof = self.parse_name_items("a trait name");
                    match trait_name {
                        Some(trait_name) => adaptations.push(TraitAdaptation::Precedence {
                            trait_name,
                            method_name: method,
                            insteadof_items: insteadof,
                        }),
                        None => {
                            self.report_error(method.source_span, "'insteadof' needs Trait::method")
                        }
                    }
                } else if self.expect_kind(T::As, "'as' or 'insteadof'") {
                    let visibility = match self.peek_kind() {
                        T::Public => Some(MemberVisibility::Public),
                        T::Protected => Some(MemberVisibility::Protected),
                        T::Private => Some(MemberVisibility::Private),
                        _ => None,
                    };
                    if visibility.is_some() {
                        self.bump_token();
                    }
                    let alias = (self.is_at_kind(T::Identifier) || self.peek_kind().is_keyword())
                        .then(|| self.parse_ident_or_keyword("an alias"));
                    adaptations.push(TraitAdaptation::Alias {
                        trait_name,
                        method_name: method,
                        alias_visibility: visibility,
                        alias_name: alias,
                    });
                }
                self.expect_semicolon();
                if self.token_index == before {
                    self.bump_token();
                }
            }
            self.expect_kind(T::RBrace, "'}'");
        } else {
            self.expect_semicolon();
        }
        ClassMember::TraitUse {
            trait_name_items: traits,
            adaptation_items: adaptations,
            source_span: self.make_span_from(start),
        }
    }
}
