//! Classes, interfaces, traits, enums and their members.

use super::PhpParser;
use crate::php_token::TokenKind;
use crate::syntax_tree::*;

impl PhpParser<'_> {
    /// `public`, `private(set)`, `static`, `abstract`, `final`, `readonly`,
    /// `var`, in any order.
    pub(super) fn parse_modifier_set(&mut self) -> ModifierSet {
        let mut modifier_set = ModifierSet::default();
        loop {
            let current_token = self.get_current_token();
            let duplicate_word = match current_token.token_kind {
                TokenKind::Public | TokenKind::Protected | TokenKind::Private => "access type",
                TokenKind::PublicSet | TokenKind::ProtectedSet | TokenKind::PrivateSet => {
                    "access type"
                }
                TokenKind::Static => "static",
                TokenKind::Abstract => "abstract",
                TokenKind::Final => "final",
                TokenKind::Readonly => "readonly",
                _ => "",
            };
            let is_duplicate = match current_token.token_kind {
                TokenKind::Public | TokenKind::Protected | TokenKind::Private => {
                    let access_visibility = match current_token.token_kind {
                        TokenKind::Public => MemberVisibility::Public,
                        TokenKind::Protected => MemberVisibility::Protected,
                        _ => MemberVisibility::Private,
                    };
                    modifier_set
                        .access_visibility
                        .replace(access_visibility)
                        .is_some()
                }
                TokenKind::PublicSet | TokenKind::ProtectedSet | TokenKind::PrivateSet => {
                    let set_visibility = match current_token.token_kind {
                        TokenKind::PublicSet => MemberVisibility::Public,
                        TokenKind::ProtectedSet => MemberVisibility::Protected,
                        _ => MemberVisibility::Private,
                    };
                    modifier_set
                        .set_visibility
                        .replace(set_visibility)
                        .is_some()
                }
                TokenKind::Static => std::mem::replace(&mut modifier_set.is_static, true),
                TokenKind::Abstract => std::mem::replace(&mut modifier_set.is_abstract, true),
                TokenKind::Final => std::mem::replace(&mut modifier_set.is_final, true),
                TokenKind::Readonly => std::mem::replace(&mut modifier_set.is_readonly, true),
                TokenKind::Var => std::mem::replace(&mut modifier_set.is_var, true),
                _ => return modifier_set,
            };
            self.bump_token();
            if is_duplicate {
                if duplicate_word.is_empty() {
                    let modifier_text =
                        String::from_utf8_lossy(self.get_token_text(current_token)).into_owned();
                    self.report_error(
                        current_token.source_span,
                        format!("duplicate modifier '{modifier_text}'"),
                    );
                } else {
                    self.report_compile_error(
                        current_token.source_span,
                        format!("Multiple {duplicate_word} modifiers are not allowed"),
                    );
                }
            }
        }
    }

    /// A named class, interface, trait or enum, after any attributes.
    pub(super) fn parse_class_declaration(
        &mut self,
        attribute_items: Vec<AttributeNode>,
        doc_comment: Option<ByteString>,
    ) -> ClassDecl {
        let start_offset = self.get_start_offset();
        let modifier_set = self.parse_modifier_set();
        let kind_token = self.bump_token();
        let class_kind = match kind_token.token_kind {
            TokenKind::Interface => ClassKind::Interface,
            TokenKind::Trait => ClassKind::Trait,
            TokenKind::Enum => ClassKind::Enum,
            _ => ClassKind::Class,
        };
        if class_kind != ClassKind::Class && !modifier_set.is_empty() {
            let found_text = self.describe_token(kind_token);
            self.report_error(kind_token.source_span, format!("syntax error: unexpected {found_text}; 'abstract', 'final' and 'readonly' only apply to classes"));
        }
        let class_name = Some(self.parse_ident("a name"));
        let enum_type = (class_kind == ClassKind::Enum && self.eat_kind(TokenKind::Colon))
            .then(|| self.parse_type_decl());
        let mut parent_name_items = Vec::new();
        if matches!(class_kind, ClassKind::Trait | ClassKind::Enum)
            && self.is_at_kind(TokenKind::Extends)
        {
            self.report_expected("'{' (traits and enums cannot extend)");
        }
        if class_kind == ClassKind::Trait && self.is_at_kind(TokenKind::Implements) {
            self.report_expected("'{' (traits cannot implement interfaces)");
        }
        if class_kind == ClassKind::Interface && self.is_at_kind(TokenKind::Implements) {
            self.report_expected("'{' (interfaces use 'extends', not 'implements')");
        }
        if self.eat_kind(TokenKind::Extends) {
            parent_name_items = if class_kind == ClassKind::Interface {
                self.parse_name_items("an interface name")
            } else {
                vec![self.parse_name("a class name")]
            };
        }
        let interface_name_items = if self.eat_kind(TokenKind::Implements) {
            self.parse_name_items("an interface name")
        } else {
            Vec::new()
        };
        let member_items = self.parse_class_body();
        ClassDecl {
            attribute_items,
            class_kind,
            modifier_set,
            class_name,
            enum_type,
            parent_name_items,
            interface_name_items,
            member_items,
            doc_comment,
            source_span: self.make_span_from(start_offset),
        }
    }

    /// `new class(...) extends X implements Y { ... }`, after `new`.
    pub(super) fn parse_anonymous_class(&mut self) -> (ClassDecl, Option<ArgItemList>) {
        let start_offset = self.get_start_offset();
        let attribute_items = self.parse_attribute_items();
        let modifier_set = self.parse_modifier_set();
        self.expect_kind(TokenKind::Class, "'class'");
        let arg_item_list = self
            .is_at_kind(TokenKind::LParen)
            .then(|| self.parse_arg_item_list());
        let parent_name_items = if self.eat_kind(TokenKind::Extends) {
            vec![self.parse_name("a class name")]
        } else {
            Vec::new()
        };
        let interface_name_items = if self.eat_kind(TokenKind::Implements) {
            self.parse_name_items("an interface name")
        } else {
            Vec::new()
        };
        let member_items = self.parse_class_body();
        let class_decl = ClassDecl {
            attribute_items,
            class_kind: ClassKind::Class,
            modifier_set,
            class_name: None,
            enum_type: None,
            parent_name_items,
            interface_name_items,
            member_items,
            doc_comment: None,
            source_span: self.make_span_from(start_offset),
        };
        (class_decl, arg_item_list)
    }

    /// PHP 8.4 property hooks: `{ get => ...; set(string $v) { ... } }`
    pub(super) fn parse_property_hook_items(&mut self) -> Vec<PropertyHook> {
        let mut hook_items = Vec::new();
        self.expect_kind(TokenKind::LBrace, "'{'");
        while !self.is_at_kind(TokenKind::RBrace) && !self.is_at_kind(TokenKind::Eof) {
            let start_offset = self.get_start_offset();
            let before_index = self.token_index;
            let attribute_items = self.parse_attribute_items();
            let modifier_set = self.parse_modifier_set();
            let by_ref = self.eat_kind(TokenKind::Amp);
            let hook_name = self.parse_ident_or_keyword("'get' or 'set'");
            let param_items = self
                .is_at_kind(TokenKind::LParen)
                .then(|| self.parse_param_items());
            let hook_body = if self.eat_kind(TokenKind::DoubleArrow) {
                let body_expr = self.parse_expr();
                self.expect_semicolon();
                HookBody::Expr(body_expr)
            } else if self.is_at_kind(TokenKind::LBrace) {
                HookBody::Block(self.parse_block())
            } else {
                self.expect_semicolon();
                HookBody::Abstract
            };
            hook_items.push(PropertyHook {
                attribute_items,
                modifier_set,
                by_ref,
                hook_name,
                param_items,
                hook_body,
                source_span: self.make_span_from(start_offset),
            });
            if self.token_index == before_index {
                self.bump_token();
            }
        }
        self.expect_kind(TokenKind::RBrace, "'}' to end the property hooks");
        hook_items
    }

    fn parse_class_body(&mut self) -> Vec<ClassMember> {
        let mut member_items = Vec::new();
        if !self.expect_kind(TokenKind::LBrace, "'{' to start the class body") {
            return member_items;
        }
        while !self.is_at_kind(TokenKind::RBrace) && !self.is_at_kind(TokenKind::Eof) {
            let before_index = self.token_index;
            if let Some(class_member) = self.parse_class_member() {
                member_items.push(class_member);
            }
            if self.token_index == before_index {
                let skipped_token = self.bump_token();
                let found_text = self.describe_token(skipped_token);
                self.report_error(
                    skipped_token.source_span,
                    format!("syntax error: unexpected {found_text} in class body"),
                );
            }
        }
        self.expect_kind(TokenKind::RBrace, "'}' to end the class body");
        member_items
    }

    fn parse_class_member(&mut self) -> Option<ClassMember> {
        let start_offset = self.get_start_offset();
        let doc_comment = self.find_doc_comment();
        let attribute_items = self.parse_attribute_items();
        let doc_comment = self.find_doc_comment().or(doc_comment);

        if self.is_at_kind(TokenKind::Use) {
            return Some(self.parse_trait_use());
        }
        if self.eat_kind(TokenKind::Case) {
            let case_name = self.parse_ident_or_keyword("an enum case name");
            let value_expr = self.eat_kind(TokenKind::Eq).then(|| self.parse_expr());
            self.expect_semicolon();
            return Some(ClassMember::EnumCase {
                attribute_items,
                case_name,
                value_expr,
                source_span: self.make_span_from(start_offset),
            });
        }

        let modifier_set = self.parse_modifier_set();
        match self.peek_kind() {
            TokenKind::Const => {
                self.bump_token();
                // `const NAME = ...` or typed `const int NAME = ...` (PHP 8.3).
                let is_untyped = (self.is_at_kind(TokenKind::Identifier)
                    || self.peek_kind().is_keyword())
                    && self.peek_kind_at(1) == TokenKind::Eq;
                // Like return types, class constant types may use `static`.
                let const_type = (!is_untyped).then(|| self.parse_any_type_decl());
                let const_items = self.parse_const_items(true);
                self.expect_semicolon();
                Some(ClassMember::Const {
                    attribute_items,
                    modifier_set,
                    const_type,
                    const_items,
                    source_span: self.make_span_from(start_offset),
                })
            }
            TokenKind::Function => {
                self.bump_token();
                let by_ref = self.eat_kind(TokenKind::Amp);
                let function_name = self.parse_ident_or_keyword("a method name");
                let param_items = self.parse_param_items();
                let return_type = self.parse_optional_return_type();
                self.begin_function_body();
                let body_items = if self.is_at_kind(TokenKind::LBrace) {
                    Some(self.parse_block())
                } else {
                    self.expect_semicolon();
                    None
                };
                let is_generator = self.end_function_body();
                Some(ClassMember::Method(Box::new(FunctionDecl {
                    attribute_items,
                    modifier_set,
                    by_ref,
                    function_name,
                    param_items,
                    return_type,
                    body_items,
                    doc_comment,
                    source_span: self.make_span_from(start_offset),
                    is_generator,
                })))
            }
            TokenKind::Variable => Some(self.parse_property(
                attribute_items,
                modifier_set,
                None,
                doc_comment,
                start_offset,
            )),
            _ if self.is_at_type_start() => {
                let property_type = self.parse_type_decl();
                Some(self.parse_property(
                    attribute_items,
                    modifier_set,
                    Some(property_type),
                    doc_comment,
                    start_offset,
                ))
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
        attribute_items: Vec<AttributeNode>,
        modifier_set: ModifierSet,
        property_type: Option<TypeNode>,
        doc_comment: Option<ByteString>,
        start_offset: u32,
    ) -> ClassMember {
        let mut property_items = Vec::new();
        let has_hook = loop {
            let property_name = self.parse_variable_ident("a property name like $value");
            let default_value = self.eat_kind(TokenKind::Eq).then(|| self.parse_expr());
            let hook_items = if self.is_at_kind(TokenKind::LBrace) {
                self.parse_property_hook_items()
            } else {
                Vec::new()
            };
            let has_hook = !hook_items.is_empty();
            property_items.push(PropertyItem {
                property_name,
                default_value,
                hook_items,
            });
            if has_hook || !self.eat_kind(TokenKind::Comma) {
                break has_hook;
            }
        };
        if !has_hook {
            self.expect_semicolon();
        }
        ClassMember::Property {
            attribute_items,
            modifier_set,
            property_type,
            property_items,
            doc_comment,
            source_span: self.make_span_from(start_offset),
        }
    }

    /// `use A, B;` or `use A, B { A::x insteadof B; B::x as y; }`
    fn parse_trait_use(&mut self) -> ClassMember {
        let start_offset = self.get_start_offset();
        self.bump_token();
        let trait_name_items = self.parse_name_items("a trait name");
        let mut adaptation_items = Vec::new();
        if self.eat_kind(TokenKind::LBrace) {
            while !self.is_at_kind(TokenKind::RBrace) && !self.is_at_kind(TokenKind::Eof) {
                let before_index = self.token_index;
                let trait_name = (self.is_at_name()
                    && self.peek_kind_at(1) == TokenKind::DoubleColon)
                    .then(|| {
                        let parsed_name = self.parse_name("a trait name");
                        self.bump_token();
                        parsed_name
                    });
                let method_name = self.parse_ident_or_keyword("a method name");
                if self.eat_kind(TokenKind::InsteadOf) {
                    let insteadof_items = self.parse_name_items("a trait name");
                    match trait_name {
                        Some(trait_name) => adaptation_items.push(TraitAdaptation::Precedence {
                            trait_name,
                            method_name,
                            insteadof_items,
                        }),
                        None => self.report_error(
                            method_name.source_span,
                            "'insteadof' needs Trait::method",
                        ),
                    }
                } else if self.expect_kind(TokenKind::As, "'as' or 'insteadof'") {
                    let alias_modifier_set = self.parse_modifier_set();
                    let alias_name = (self.is_at_kind(TokenKind::Identifier)
                        || self.peek_kind().is_keyword())
                    .then(|| self.parse_ident_or_keyword("an alias"));
                    adaptation_items.push(TraitAdaptation::Alias {
                        trait_name,
                        method_name,
                        alias_modifier_set,
                        alias_name,
                    });
                }
                self.expect_semicolon();
                if self.token_index == before_index {
                    self.bump_token();
                }
            }
            self.expect_kind(TokenKind::RBrace, "'}'");
        } else {
            self.expect_semicolon();
        }
        ClassMember::TraitUse {
            trait_name_items,
            adaptation_items,
            source_span: self.make_span_from(start_offset),
        }
    }
}
