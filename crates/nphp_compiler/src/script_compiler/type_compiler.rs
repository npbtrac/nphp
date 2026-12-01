//! Type declarations.
//!
//! A type written in the source (`?int`, `A|B`, `(A&B)|null`) becomes a
//! [`TypeDecl`]: a mask of built-in types and a list of classes. Class
//! names are resolved here, except `self` and `parent`, which the VM
//! resolves when the code runs (a trait's `self` is the class using it).
//! The checks PHP makes on the written type (`Duplicate type int is
//! redundant`, `void` in a union, ...) are made here too.

use nphp_syntax::SourceSpan;
use nphp_syntax::syntax_tree::{
    ExprKind, ExprNode, NameKind, NameNode, ParamNode, StmtKind, StmtNode, TypeNode,
};

use super::{CompileError, FunctionCompiler};
use crate::bytecode::{ClassTypeItem, CompileDiagnostic, TypeDecl};

/// Where a type is written: some types are only allowed in some places.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TypePlace {
    Parameter,
    Return,
    Property,
    Constant,
}

impl<'compile> FunctionCompiler<'compile> {
    /// Finds the file's `declare(strict_types=...)`: valid only before any
    /// other statement (other `declare`s aside).
    pub(super) fn read_strict_types(
        &mut self,
        stmt_items: &[StmtNode],
    ) -> Result<(), CompileError> {
        for stmt_node in stmt_items {
            let StmtKind::Declare {
                directive_items,
                body_items,
            } = &stmt_node.stmt_kind
            else {
                break;
            };
            for (directive_name, directive_value) in directive_items {
                if !directive_name
                    .name_text
                    .get_byte_slice()
                    .eq_ignore_ascii_case(b"strict_types")
                {
                    continue;
                }
                let strict_value = match directive_value.expr_kind {
                    ExprKind::Int(strict_value @ (0 | 1)) if body_items.is_none() => strict_value,
                    ExprKind::Int(0 | 1) => continue,
                    _ => {
                        return Err(self.make_fatal_error(
                            "strict_types declaration must have 0 or 1 as its value".to_string(),
                            directive_value.source_span,
                        ));
                    }
                };
                let mut script_state = self.script_state.borrow_mut();
                script_state.is_strict = strict_value == 1;
                script_state
                    .strict_declare_offset_set
                    .insert(stmt_node.source_span.start_offset);
            }
        }
        Ok(())
    }

    /// A parameter's type, with `int $x = null` made nullable (deprecated)
    /// and a literal default value checked against it.
    pub(super) fn compile_parameter_type(
        &mut self,
        type_node: &TypeNode,
        param_node: &ParamNode,
        line_number: u32,
    ) -> Result<TypeDecl, CompileError> {
        let mut type_decl = self.compile_type_decl(type_node, TypePlace::Parameter)?;
        let Some(default_expr) = &param_node.default_value else {
            return Ok(type_decl);
        };
        let parameter_name =
            String::from_utf8_lossy(param_node.param_name.name_text.get_byte_slice()).into_owned();
        let literal_mask = find_literal_mask(default_expr);
        if literal_mask == Some(TypeDecl::NULL_MASK) {
            if !type_decl.allows_null() {
                type_decl.type_mask |= TypeDecl::NULL_MASK;
                self.script_state
                    .borrow_mut()
                    .compile_diagnostic_items
                    .push(CompileDiagnostic {
                        is_deprecation: true,
                        diagnostic_message: format!(
                            "{}(): Implicitly marking parameter ${parameter_name} as nullable is deprecated, the explicit nullable type must be used instead",
                            String::from_utf8_lossy(&self.get_display_name())
                        ),
                        line_number,
                    });
            }
            return Ok(type_decl);
        }
        if let Some(literal_mask) = literal_mask {
            let is_allowed = type_decl.type_mask & literal_mask != 0
                || (literal_mask == TypeDecl::INT_MASK
                    && type_decl.type_mask & TypeDecl::FLOAT_MASK != 0);
            if !is_allowed {
                let value_word = match literal_mask {
                    TypeDecl::INT_MASK => "int",
                    TypeDecl::FLOAT_MASK => "float",
                    TypeDecl::STRING_MASK => "string",
                    TypeDecl::ARRAY_MASK => "array",
                    TypeDecl::TRUE_MASK | TypeDecl::FALSE_MASK => "bool",
                    _ => "null",
                };
                return Err(self.make_fatal_error(
                    format!(
                        "Cannot use {value_word} as default value for parameter ${parameter_name} of type {}",
                        self.format_written_type(&type_decl)
                    ),
                    default_expr.source_span,
                ));
            }
        }
        Ok(type_decl)
    }

    /// The function's return type, with PHP's checks on where one may be.
    pub(super) fn compile_return_type(&mut self, type_node: &TypeNode) -> Result<(), CompileError> {
        if let Some(class_context) = &self.class_context {
            let method_name = class_context.method_name.to_ascii_lowercase();
            if matches!(method_name.as_slice(), b"__construct" | b"__destruct") {
                return Err(self.make_fatal_error(
                    format!(
                        "Method {}::{}() cannot declare a return type",
                        String::from_utf8_lossy(&class_context.class_name),
                        String::from_utf8_lossy(&class_context.method_name)
                    ),
                    type_node_span(type_node),
                ));
            }
        }
        let return_type = self.compile_type_decl(type_node, TypePlace::Return)?;
        if self.compiled_function.is_generator && !allows_generator(&return_type) {
            return Err(self.make_fatal_error(
                format!(
                    "Generator return type must be a supertype of Generator, {} given",
                    self.format_written_type(&return_type)
                ),
                type_node_span(type_node),
            ));
        }
        self.compiled_function.return_type = Some(return_type);
        Ok(())
    }

    /// `yield` is only allowed in a function.
    pub(super) fn check_yield_place(&self, source_span: SourceSpan) -> Result<(), CompileError> {
        if self.compiled_function.is_generator {
            return Ok(());
        }
        let place_text = if self.class_context.is_some() && !self.is_closure {
            "The \"yield\" expression can not be used inside a property hook or initializer"
        } else {
            "The \"yield\" expression can only be used inside a function"
        };
        Err(self.make_fatal_error(place_text.to_string(), source_span))
    }

    /// `return` in a function with a return type: `void` takes no value,
    /// `never` no `return` at all, any other type a value.
    pub(super) fn check_return_statement(
        &self,
        return_expr: Option<&ExprNode>,
        source_span: SourceSpan,
    ) -> Result<(), CompileError> {
        let Some(return_type) = &self.compiled_function.return_type else {
            return Ok(());
        };
        // A generator's `return` gives `getReturn()`'s value.
        if self.compiled_function.is_generator {
            return Ok(());
        }
        if return_type.type_mask == TypeDecl::VOID_MASK {
            if let Some(return_expr) = return_expr {
                let hint_text = if find_literal_mask(return_expr) == Some(TypeDecl::NULL_MASK) {
                    " (did you mean \"return;\" instead of \"return null;\"?)"
                } else {
                    ""
                };
                return Err(self.make_fatal_error(
                    format!("A void function must not return a value{hint_text}"),
                    source_span,
                ));
            }
            return Ok(());
        }
        if return_type.type_mask == TypeDecl::NEVER_MASK {
            return Err(self.make_fatal_error(
                "A never-returning function must not return".to_string(),
                source_span,
            ));
        }
        if return_expr.is_none() {
            let hint_text = if return_type.allows_null() {
                " (did you mean \"return null;\" instead of \"return;\"?)"
            } else {
                ""
            };
            return Err(self.make_fatal_error(
                format!("A function with return type must return a value{hint_text}"),
                source_span,
            ));
        }
        Ok(())
    }

    /// The [`TypeDecl`] of a written type.
    pub(super) fn compile_type_decl(
        &self,
        type_node: &TypeNode,
        type_place: TypePlace,
    ) -> Result<TypeDecl, CompileError> {
        let mut type_decl = TypeDecl::default();
        match type_node {
            TypeNode::Named(name_node) => {
                self.add_named_type(&mut type_decl, name_node, type_place, true)?;
            }
            TypeNode::Nullable(inner_node) => {
                let TypeNode::Named(name_node) = &**inner_node else {
                    unreachable!("the parser only allows ?Name");
                };
                self.add_named_type(&mut type_decl, name_node, type_place, true)?;
                let type_text = self.format_written_type(&type_decl);
                if type_decl.type_mask == TypeDecl::MIXED_MASK && type_decl.class_items.is_empty() {
                    return Err(self.make_fatal_error(
                        "Type mixed cannot be marked as nullable since mixed already includes null"
                            .to_string(),
                        name_node.source_span,
                    ));
                }
                if type_decl.type_mask & TypeDecl::NULL_MASK != 0 {
                    return Err(self.make_fatal_error(
                        "null cannot be marked as nullable".to_string(),
                        name_node.source_span,
                    ));
                }
                if type_decl.type_mask & (TypeDecl::VOID_MASK | TypeDecl::NEVER_MASK) != 0 {
                    return Err(self.make_fatal_error(
                        format!("{type_text} cannot be marked as nullable"),
                        name_node.source_span,
                    ));
                }
                type_decl.type_mask |= TypeDecl::NULL_MASK;
            }
            TypeNode::Union(member_items) => {
                for member_node in member_items {
                    match member_node {
                        TypeNode::Named(name_node) => {
                            self.add_named_type(&mut type_decl, name_node, type_place, false)?;
                        }
                        TypeNode::Intersection(name_items) => {
                            let intersection_item =
                                self.compile_intersection(name_items, type_place)?;
                            type_decl.class_items.push(intersection_item);
                        }
                        _ => unreachable!("the parser only allows names and intersections"),
                    }
                }
                let has_iterable = member_items.iter().any(|member_node| {
                    matches!(member_node, TypeNode::Named(name_node)
                        if name_node.name_kind == NameKind::Unqualified
                            && name_node.name_text.get_byte_slice().eq_ignore_ascii_case(b"iterable"))
                });
                self.check_union_type(&type_decl, has_iterable, type_node_span(type_node))?;
            }
            TypeNode::Intersection(name_items) => {
                let intersection_item = self.compile_intersection(name_items, type_place)?;
                type_decl.class_items.push(intersection_item);
            }
        }
        Ok(type_decl)
    }

    /// One name of a type: a built-in type or a class.
    fn add_named_type(
        &self,
        type_decl: &mut TypeDecl,
        name_node: &NameNode,
        type_place: TypePlace,
        is_standalone: bool,
    ) -> Result<(), CompileError> {
        let name_bytes = name_node.name_text.get_byte_slice();
        let lower_name = name_bytes.to_ascii_lowercase();
        let span = name_node.source_span;
        let builtin_mask = if name_node.name_kind == NameKind::Unqualified {
            match lower_name.as_slice() {
                b"null" => Some(TypeDecl::NULL_MASK),
                b"false" => Some(TypeDecl::FALSE_MASK),
                b"true" => Some(TypeDecl::TRUE_MASK),
                b"bool" => Some(TypeDecl::BOOL_MASK),
                b"int" => Some(TypeDecl::INT_MASK),
                b"float" => Some(TypeDecl::FLOAT_MASK),
                b"string" => Some(TypeDecl::STRING_MASK),
                b"array" => Some(TypeDecl::ARRAY_MASK),
                b"object" => Some(TypeDecl::OBJECT_MASK),
                b"callable" => Some(TypeDecl::CALLABLE_MASK),
                b"mixed" => Some(TypeDecl::MIXED_MASK),
                b"void" => Some(TypeDecl::VOID_MASK),
                b"never" => Some(TypeDecl::NEVER_MASK),
                b"static" => Some(TypeDecl::STATIC_MASK),
                _ => None,
            }
        } else {
            None
        };
        if let Some(builtin_mask) = builtin_mask {
            let type_word = String::from_utf8_lossy(&lower_name).into_owned();
            if !is_standalone && matches!(lower_name.as_slice(), b"mixed" | b"void" | b"never") {
                let error_message = match lower_name.as_slice() {
                    b"mixed" => "Type mixed can only be used as a standalone type".to_string(),
                    b"void" => "Void can only be used as a standalone type".to_string(),
                    _ => "never can only be used as a standalone type".to_string(),
                };
                return Err(self.make_fatal_error(error_message, span));
            }
            if matches!(lower_name.as_slice(), b"void" | b"never")
                && type_place != TypePlace::Return
            {
                let place_word = match type_place {
                    TypePlace::Parameter => "a parameter",
                    TypePlace::Property => "a property",
                    _ => "a constant",
                };
                return Err(self.make_fatal_error(
                    format!("{type_word} cannot be used as {place_word} type"),
                    span,
                ));
            }
            if lower_name == b"static" {
                if !matches!(type_place, TypePlace::Return | TypePlace::Constant) {
                    // The parser reads `static` there as a modifier; this
                    // only catches what gets through.
                    return Err(self.make_fatal_error(
                        "Cannot use \"static\" as a type here".to_string(),
                        span,
                    ));
                }
                if self.class_context.is_none() && !self.is_closure {
                    return Err(self.make_fatal_error(
                        "Cannot use \"static\" when no class scope is active".to_string(),
                        span,
                    ));
                }
            }
            if lower_name == b"callable" && type_place == TypePlace::Property {
                let property_label = match &self.class_context {
                    Some(class_context) => format!(
                        "{}::${}",
                        String::from_utf8_lossy(&class_context.class_name),
                        String::from_utf8_lossy(&class_context.property_name)
                    ),
                    None => "Property".to_string(),
                };
                return Err(self.make_fatal_error(
                    format!("Property {property_label} cannot have type callable"),
                    span,
                ));
            }
            if type_decl.type_mask & builtin_mask != 0
                || (lower_name == b"bool" && type_decl.type_mask & TypeDecl::BOOL_MASK != 0)
            {
                return Err(
                    self.make_fatal_error(format!("Duplicate type {type_word} is redundant"), span)
                );
            }
            if matches!(lower_name.as_slice(), b"true" | b"false")
                && type_decl.type_mask & TypeDecl::BOOL_MASK != 0
            {
                return Err(self.make_fatal_error(
                    "Type contains both true and false, bool must be used instead".to_string(),
                    span,
                ));
            }
            type_decl.type_mask |= builtin_mask;
            return Ok(());
        }
        if name_node.name_kind == NameKind::Unqualified && lower_name == b"iterable" {
            type_decl.type_mask |= TypeDecl::ARRAY_MASK;
            type_decl
                .class_items
                .push(ClassTypeItem::Named(Box::from(&b"Traversable"[..])));
            return Ok(());
        }
        let class_name = self.resolve_type_class_name(name_node)?;
        let is_duplicate = type_decl.class_items.iter().any(|class_item| {
            matches!(class_item, ClassTypeItem::Named(existing_name)
                if existing_name.eq_ignore_ascii_case(&class_name))
        });
        if is_duplicate {
            return Err(self.make_fatal_error(
                format!(
                    "Duplicate type {} is redundant",
                    String::from_utf8_lossy(&class_name)
                ),
                span,
            ));
        }
        type_decl
            .class_items
            .push(ClassTypeItem::Named(class_name.into()));
        Ok(())
    }

    /// `A&B`: classes only.
    fn compile_intersection(
        &self,
        name_items: &[TypeNode],
        type_place: TypePlace,
    ) -> Result<ClassTypeItem, CompileError> {
        let _ = type_place;
        let mut class_name_items: Vec<Box<[u8]>> = Vec::new();
        for member_node in name_items {
            let TypeNode::Named(name_node) = member_node else {
                unreachable!("an intersection holds names");
            };
            let lower_name = name_node.name_text.get_byte_slice().to_ascii_lowercase();
            let is_builtin = name_node.name_kind == NameKind::Unqualified
                && matches!(
                    lower_name.as_slice(),
                    b"null"
                        | b"false"
                        | b"true"
                        | b"bool"
                        | b"int"
                        | b"float"
                        | b"string"
                        | b"array"
                        | b"object"
                        | b"callable"
                        | b"mixed"
                        | b"void"
                        | b"never"
                        | b"iterable"
                        | b"static"
                );
            let is_relative = matches!(lower_name.as_slice(), b"self" | b"parent");
            let is_resolvable = self
                .class_context
                .as_ref()
                .is_some_and(|class_context| class_context.trait_name.is_empty());
            if is_builtin || (is_relative && !is_resolvable) {
                return Err(self.make_fatal_error(
                    format!(
                        "Type {} cannot be part of an intersection type",
                        String::from_utf8_lossy(&lower_name)
                    ),
                    name_node.source_span,
                ));
            }
            let class_name = self.resolve_type_class_name(name_node)?;
            if class_name_items
                .iter()
                .any(|existing_name| existing_name.eq_ignore_ascii_case(&class_name))
            {
                return Err(self.make_fatal_error(
                    format!(
                        "Duplicate type {} is redundant",
                        String::from_utf8_lossy(&class_name)
                    ),
                    name_node.source_span,
                ));
            }
            class_name_items.push(class_name.into());
        }
        Ok(ClassTypeItem::Intersection(class_name_items))
    }

    /// A class name in a type; `self` and `parent` stay (in lowercase).
    fn resolve_type_class_name(&self, name_node: &NameNode) -> Result<Vec<u8>, CompileError> {
        let lower_name = name_node.name_text.get_byte_slice().to_ascii_lowercase();
        if name_node.name_kind == NameKind::Unqualified
            && matches!(lower_name.as_slice(), b"self" | b"parent")
        {
            let keyword_text = String::from_utf8_lossy(&lower_name).into_owned();
            match &self.class_context {
                None if !self.is_closure => {
                    return Err(self.make_fatal_error(
                        format!("Cannot use \"{keyword_text}\" when no class scope is active"),
                        name_node.source_span,
                    ));
                }
                Some(class_context)
                    if lower_name == b"parent"
                        && !class_context.has_parent
                        && class_context.trait_name.is_empty() =>
                {
                    return Err(self.make_fatal_error(
                        "Cannot use \"parent\" when current class scope has no parent".to_string(),
                        name_node.source_span,
                    ));
                }
                _ => {}
            }
            return Ok(lower_name);
        }
        Ok(self.resolve_class_name(name_node))
    }

    /// The checks on a union type as a whole.
    fn check_union_type(
        &self,
        type_decl: &TypeDecl,
        has_iterable: bool,
        source_span: SourceSpan,
    ) -> Result<(), CompileError> {
        let type_text = self.format_written_type(type_decl);
        let named_count = type_decl
            .class_items
            .iter()
            .filter(|class_item| matches!(class_item, ClassTypeItem::Named(_)))
            .count();
        // `iterable`'s `Traversable` doesn't count.
        let has_named_class = named_count > usize::from(has_iterable);
        if type_decl.type_mask & TypeDecl::OBJECT_MASK != 0 && has_named_class {
            return Err(self.make_fatal_error(
                format!(
                    "Type {type_text} contains both object and a class type, which is redundant"
                ),
                source_span,
            ));
        }
        if type_decl.type_mask == TypeDecl::NULL_MASK && type_decl.class_items.is_empty() {
            return Err(self.make_fatal_error(
                "Type null cannot be part of a union type".to_string(),
                source_span,
            ));
        }
        Ok(())
    }

    /// A type as written, for compile errors (`self` stays `self`).
    pub(super) fn format_written_type(&self, type_decl: &TypeDecl) -> String {
        type_decl.format_type(&|class_name| String::from_utf8_lossy(class_name).into_owned())
    }
}

/// Where a type node starts, for messages.
fn type_node_span(type_node: &TypeNode) -> SourceSpan {
    match type_node {
        TypeNode::Named(name_node) => name_node.source_span,
        TypeNode::Nullable(inner_node) => type_node_span(inner_node),
        TypeNode::Union(member_items) | TypeNode::Intersection(member_items) => {
            type_node_span(&member_items[0])
        }
    }
}

/// The type of a literal value (`null`, `1`, `'a'`, `[]`, `true`), as a
/// [`TypeDecl`] mask; `None` for anything else.
pub(super) fn find_literal_mask(value_expr: &ExprNode) -> Option<u32> {
    match &value_expr.expr_kind {
        ExprKind::Int(_) => Some(TypeDecl::INT_MASK),
        ExprKind::Float(_) => Some(TypeDecl::FLOAT_MASK),
        ExprKind::String(_) => Some(TypeDecl::STRING_MASK),
        ExprKind::Array { .. } => Some(TypeDecl::ARRAY_MASK),
        ExprKind::Name(name_node) => {
            let name_bytes = name_node.name_text.get_byte_slice();
            let short_name = name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes);
            if short_name.eq_ignore_ascii_case(b"null") {
                Some(TypeDecl::NULL_MASK)
            } else if short_name.eq_ignore_ascii_case(b"true") {
                Some(TypeDecl::TRUE_MASK)
            } else if short_name.eq_ignore_ascii_case(b"false") {
                Some(TypeDecl::FALSE_MASK)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Whether a generator may declare this return type: `Generator` or one
/// of its supertypes.
fn allows_generator(return_type: &TypeDecl) -> bool {
    if return_type.type_mask & (TypeDecl::OBJECT_MASK) != 0
        || return_type.type_mask == TypeDecl::MIXED_MASK
    {
        return true;
    }
    return_type.class_items.iter().any(|class_item| {
        matches!(class_item, ClassTypeItem::Named(class_name)
            if [&b"generator"[..], b"iterator", b"traversable"]
                .contains(&class_name.to_ascii_lowercase().as_slice()))
    })
}
