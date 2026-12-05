//! Classes: their declarations, and the expressions that work with
//! objects (`new`, `->`, `::`, `instanceof`, `clone`).
//!
//! A class compiles to a [`CompiledClass`]: its methods are ordinary
//! compiled functions, and each class constant and property default is a
//! small *initializer* function that the VM runs the first time the value
//! is needed (as php-src evaluates them when a class is first used).

use nphp_syntax::SourceSpan;
use nphp_syntax::syntax_tree::{
    ArgItemList, BinaryOp, ByteString, ClassDecl, ClassKind, ClassMember, ExprKind, ExprNode,
    FunctionDecl, HookBody, IdentNode, MemberName, MemberVisibility as SyntaxVisibility,
    ModifierSet, NameKind, NameNode, NewClass, ParamNode, PropertyHook, StmtKind, StmtNode,
    TraitAdaptation, TypeNode,
};

use super::type_compiler::{TypePlace, find_literal_mask};
use super::{CompileError, FunctionCompiler};
use crate::bytecode::{
    ClassConstantInfo, ClassFlavor, ClassMethodInfo, ClassPropertyInfo, ClassReference,
    CompileDiagnostic, CompiledClass, ConstantValue, ElementPath, EnumBacking, FetchMode,
    Instruction, MemberNameOperand, MemberVisibility, Operand, PathRoot, PropertyHookInfo,
    StoreTarget, TraitRule, TraitUseInfo, TypeDecl,
};

/// What [`FunctionCompiler::compile_property_flags`] checks.
struct PropertyFlagInput<'flag> {
    class_text: &'flag str,
    property_name: &'flag [u8],
    type_node: Option<&'flag TypeNode>,
    modifier_set: &'flag ModifierSet,
    is_class_readonly: bool,
    has_hook: bool,
    default_expr: Option<&'flag ExprNode>,
    source_span: SourceSpan,
}

/// What [`FunctionCompiler::compile_property_flags`] finds.
struct PropertyFlagOutput {
    property_type: Option<TypeDecl>,
    is_readonly: bool,
    set_visibility: Option<MemberVisibility>,
}

/// Public is the widest visibility, private the narrowest.
fn get_visibility_rank(visibility: MemberVisibility) -> u8 {
    match visibility {
        MemberVisibility::Public => 2,
        MemberVisibility::Protected => 1,
        MemberVisibility::Private => 0,
    }
}

/// The class whose code is being compiled, for `self`, `parent`,
/// `__CLASS__` and `__METHOD__`.
#[derive(Debug, Clone, Default)]
pub(super) struct ClassContext {
    pub(super) class_name: Vec<u8>,
    pub(super) has_parent: bool,
    /// The method being compiled; empty in an initializer.
    pub(super) method_name: Vec<u8>,
    /// In a trait or an anonymous class, `__CLASS__` is known only when
    /// the code runs.
    pub(super) is_runtime_name: bool,
    /// In a trait: its name (`__TRAIT__`).
    pub(super) trait_name: Vec<u8>,
    /// In a property hook: the property's name (`__PROPERTY__`).
    pub(super) property_name: Vec<u8>,
}

/// The magic methods an enum may not have.
const ENUM_FORBIDDEN_MAGIC_ITEMS: &[&[u8]] = &[
    b"__construct",
    b"__destruct",
    b"__clone",
    b"__get",
    b"__set",
    b"__unset",
    b"__isset",
    b"__toString",
    b"__debugInfo",
    b"__serialize",
    b"__unserialize",
    b"__sleep",
    b"__wakeup",
    b"__set_state",
];

impl<'compile> FunctionCompiler<'compile> {
    /// A class declaration statement: the class is declared when the
    /// statement runs. A top-level class that implements no interface is
    /// also declared before the script starts when its parent (if any)
    /// already exists then, so code above it can use it, as in PHP.
    pub(super) fn compile_class_statement(
        &mut self,
        class_decl: &ClassDecl,
        is_top_level: bool,
    ) -> Result<(), CompileError> {
        let class_index = self.compile_class_declaration(class_decl)?;
        let mut script_state = self.script_state.borrow_mut();
        let compiled_class = &script_state.class_items[class_index as usize];
        // php-src doesn't bind early a class that implements interfaces
        // or uses traits (an enum implements `UnitEnum`, and a class with
        // `__toString()` implements `Stringable`).
        if is_top_level
            && compiled_class.interface_name_items.is_empty()
            && compiled_class.trait_use_items.is_empty()
            && compiled_class.class_flavor != ClassFlavor::Enum
            && !compiled_class
                .method_items
                .iter()
                .any(|method_info| method_info.method_name.eq_ignore_ascii_case(b"__toString"))
        {
            script_state.early_class_items.push(class_index);
        }
        drop(script_state);
        self.current_line = self.find_line_number(class_decl.source_span);
        self.emit_instruction(Instruction::DeclareClass { class_index });
        Ok(())
    }

    /// `new Class(...)`: the object is created before the arguments are
    /// evaluated.
    pub(super) fn compile_new_expression(
        &mut self,
        new_class: &NewClass,
        arg_items: Option<&ArgItemList>,
        new_expr: &ExprNode,
    ) -> Result<Operand, CompileError> {
        let class_reference = match new_class {
            NewClass::Expr(class_expr) => self.compile_class_reference(class_expr)?,
            NewClass::Anonymous(class_decl) => {
                ClassReference::Anonymous(self.compile_class_declaration(class_decl)?)
            }
        };
        let new_line = self.find_line_number(new_expr.source_span);
        self.current_line = new_line;
        let result_slot = self.allocate_temporary();
        self.emit_instruction(Instruction::NewObject {
            class_reference,
            result_slot,
        });
        match arg_items {
            None => {}
            Some(ArgItemList::List(arg_node_items)) => {
                self.compile_argument_items(arg_node_items)?
            }
            Some(ArgItemList::FirstClassCallable) => {
                return Err(self.make_fatal_error(
                    "Cannot create Closure for new expression".to_string(),
                    new_expr.source_span,
                ));
            }
        }
        self.current_line = new_line;
        self.emit_instruction(Instruction::DoCall { result_slot: None });
        Ok(Operand::Temporary(result_slot))
    }

    /// A `->` / `?->` / `[...]` chain. When a link is `?->` and its object
    /// is null, the whole rest of the chain is skipped and gives null.
    pub(super) fn compile_chain_expression(
        &mut self,
        chain_expr: &ExprNode,
        fetch_mode: FetchMode,
    ) -> Result<Operand, CompileError> {
        if !has_nullsafe_link(chain_expr) {
            return self.compile_chain_link(chain_expr, fetch_mode);
        }
        let result_slot = self.allocate_temporary();
        self.nullsafe_jump_stack.push((result_slot, Vec::new()));
        let value_operand = self.compile_chain_link(chain_expr, fetch_mode);
        let (_, jump_items) = self.nullsafe_jump_stack.pop().expect("pushed above");
        self.emit_instruction(Instruction::Copy {
            value_operand: value_operand?,
            result_slot,
        });
        for jump_index in jump_items {
            self.patch_jump_here(jump_index);
        }
        Ok(Operand::Temporary(result_slot))
    }

    /// `$object->method(...)` (or `?->`).
    pub(super) fn compile_method_call(
        &mut self,
        call_expr: &ExprNode,
        result_slot: Option<u32>,
    ) -> Result<(), CompileError> {
        let ExprKind::MethodCall {
            object_expr,
            method_name,
            arg_items,
            is_nullsafe,
        } = &call_expr.expr_kind
        else {
            unreachable!("only called for method calls");
        };
        if matches!(arg_items, ArgItemList::FirstClassCallable) && has_nullsafe_link(call_expr) {
            return Err(self.make_fatal_error(
                "Cannot combine nullsafe operator with Closure creation".to_string(),
                call_expr.source_span,
            ));
        }
        let object_operand = self.compile_chain_object(object_expr, FetchMode::Read)?;
        if *is_nullsafe {
            self.emit_nullsafe_jump(object_operand, false);
        }
        self.check_method_name(method_name)?;
        let method_name = self.compile_member_name(method_name)?;
        let call_line = self.find_line_number(call_expr.source_span);
        self.current_line = call_line;
        self.emit_instruction(Instruction::InitMethodCall {
            object_operand,
            method_name,
        });
        self.finish_call(arg_items, result_slot, call_line)
    }

    /// `Class::method(...)`, `parent::method(...)`, `static::method(...)`.
    pub(super) fn compile_static_call(
        &mut self,
        call_expr: &ExprNode,
        result_slot: Option<u32>,
    ) -> Result<(), CompileError> {
        let ExprKind::StaticCall {
            class_expr,
            method_name,
            arg_items,
        } = &call_expr.expr_kind
        else {
            unreachable!("only called for static calls");
        };
        // `parent::$name::get()` / `parent::$name::set($value)` in a hook.
        if let ExprKind::StaticPropertyFetch {
            class_expr: parent_expr,
            property_expr,
        } = &class_expr.expr_kind
            && let ExprKind::Name(parent_name) = &parent_expr.expr_kind
            && parent_name.name_text.matches_ignoring_case("parent")
            && let ExprKind::Variable(property_name) = &property_expr.expr_kind
            && let MemberName::Ident(hook_ident) = method_name
            && let ArgItemList::List(arg_node_items) = arg_items
        {
            let hook_word = hook_ident.name_text.get_byte_slice().to_ascii_lowercase();
            if hook_word == b"get" || hook_word == b"set" {
                let hook_text = String::from_utf8_lossy(&hook_word).into_owned();
                let call_text = format!(
                    "parent::${}::{hook_text}()",
                    String::from_utf8_lossy(property_name.get_byte_slice())
                );
                let current_property = self
                    .class_context
                    .as_ref()
                    .map(|class_context| class_context.property_name.clone())
                    .unwrap_or_default();
                let call_error = if self.class_context.is_none() {
                    Some("Cannot use \"parent\" when no class scope is active".to_string())
                } else if current_property.is_empty() {
                    Some(format!("Must not use {call_text} outside a property hook"))
                } else if current_property != property_name.get_byte_slice() {
                    Some(format!(
                        "Must not use {call_text} in a different property (${})",
                        String::from_utf8_lossy(&current_property)
                    ))
                } else if !self.class_context.as_ref().is_some_and(|class_context| {
                    class_context.method_name.ends_with(hook_text.as_bytes())
                }) {
                    let other_hook = if hook_text == "get" { "set" } else { "get" };
                    Some(format!(
                        "Must not use {call_text} in a different property hook ({other_hook})"
                    ))
                } else {
                    None
                };
                if let Some(call_error) = call_error {
                    return Err(self.make_fatal_error(call_error, call_expr.source_span));
                }
                let property_name_index = self.add_constant_index(ConstantValue::String(
                    property_name.get_byte_slice().into(),
                ));
                let call_line = self.find_line_number(call_expr.source_span);
                self.current_line = call_line;
                self.emit_instruction(Instruction::InitParentHookCall {
                    property_name_index,
                    is_set: hook_word == b"set",
                });
                self.compile_argument_items(arg_node_items)?;
                self.current_line = call_line;
                self.emit_instruction(Instruction::DoCall { result_slot });
                return Ok(());
            }
        }
        let class_reference = self.compile_class_reference(class_expr)?;
        self.check_method_name(method_name)?;
        let method_name = self.compile_member_name(method_name)?;
        let call_line = self.find_line_number(call_expr.source_span);
        self.current_line = call_line;
        self.emit_instruction(Instruction::InitStaticCall {
            class_reference,
            method_name,
        });
        self.finish_call(arg_items, result_slot, call_line)
    }

    /// `Class::$property`, read.
    pub(super) fn compile_static_property_fetch(
        &mut self,
        class_expr: &ExprNode,
        property_expr: &ExprNode,
        fetch_mode: FetchMode,
        fetch_expr: &ExprNode,
    ) -> Result<Operand, CompileError> {
        let class_reference = self.compile_class_reference(class_expr)?;
        // `A::$$name` and `A::${expr}`: the name is known when it runs.
        if let ExprKind::VariableVariable(name_expr) = &property_expr.expr_kind {
            let name_operand = self.compile_expression(name_expr)?;
            self.current_line = self.find_line_number(fetch_expr.source_span);
            let result_slot = self.allocate_temporary();
            self.emit_instruction(Instruction::FetchDynamicStaticProperty {
                class_reference,
                name_operand,
                fetch_mode,
                result_slot,
            });
            return Ok(Operand::Temporary(result_slot));
        }
        let property_name_index = self.read_static_property_name(property_expr)?;
        self.current_line = self.find_line_number(fetch_expr.source_span);
        let result_slot = self.allocate_temporary();
        self.emit_instruction(Instruction::FetchStaticProperty {
            class_reference,
            property_name_index,
            fetch_mode,
            result_slot,
        });
        Ok(Operand::Temporary(result_slot))
    }

    /// `Class::CONSTANT` and `Class::class`.
    pub(super) fn compile_class_constant_fetch(
        &mut self,
        class_expr: &ExprNode,
        const_name: &MemberName,
        fetch_expr: &ExprNode,
    ) -> Result<Operand, CompileError> {
        let MemberName::Ident(const_ident) = const_name else {
            return Err(self.make_unsupported_error(
                "dynamic class constant names".to_string(),
                fetch_expr.source_span,
            ));
        };
        let constant_name = const_ident.name_text.get_byte_slice();
        if constant_name.eq_ignore_ascii_case(b"class") {
            // `Foo::class` is the resolved name, known while compiling
            // (the class doesn't need to exist).
            if let ExprKind::Name(name_node) = &class_expr.expr_kind
                && !is_special_class_name(name_node)
            {
                let class_name = self.resolve_class_name(name_node);
                return Ok(self.add_constant(ConstantValue::String(class_name.into())));
            }
            let class_reference = self.compile_class_reference(class_expr)?;
            self.current_line = self.find_line_number(fetch_expr.source_span);
            let result_slot = self.allocate_temporary();
            self.emit_instruction(Instruction::FetchClassName {
                class_reference,
                result_slot,
            });
            return Ok(Operand::Temporary(result_slot));
        }
        let class_reference = self.compile_class_reference(class_expr)?;
        let constant_name_index =
            self.add_constant_index(ConstantValue::String(constant_name.into()));
        self.current_line = self.find_line_number(fetch_expr.source_span);
        let result_slot = self.allocate_temporary();
        self.emit_instruction(Instruction::FetchClassConstant {
            class_reference,
            constant_name_index,
            result_slot,
        });
        Ok(Operand::Temporary(result_slot))
    }

    /// `value instanceof Class`.
    pub(super) fn compile_instanceof_expression(
        &mut self,
        operand_expr: &ExprNode,
        class_expr: &ExprNode,
    ) -> Result<Operand, CompileError> {
        let value_operand = self.compile_expression(operand_expr)?;
        let class_reference = self.compile_class_reference(class_expr)?;
        let result_slot = self.allocate_temporary();
        self.emit_instruction(Instruction::InstanceOf {
            value_operand,
            class_reference,
            result_slot,
        });
        Ok(Operand::Temporary(result_slot))
    }

    /// A store target that is a property (`$obj->p`) or a static property
    /// (`A::$p`), as the root of an element path.
    pub(super) fn compile_member_store_target(
        &mut self,
        target_expr: &ExprNode,
    ) -> Result<StoreTarget, CompileError> {
        let path_root = match &target_expr.expr_kind {
            ExprKind::PropertyFetch {
                object_expr,
                property_name,
                is_nullsafe,
            } => {
                if *is_nullsafe {
                    return Err(self.make_fatal_error(
                        "Can't use nullsafe operator in write context".to_string(),
                        target_expr.source_span,
                    ));
                }
                if matches!(
                    object_expr.expr_kind,
                    ExprKind::ClassConstFetch { .. }
                        | ExprKind::Name(_)
                        | ExprKind::String(_)
                        | ExprKind::Int(_)
                        | ExprKind::Float(_)
                        | ExprKind::Array { .. }
                ) {
                    return Err(self.make_fatal_error(
                        "Cannot use temporary expression in write context".to_string(),
                        target_expr.source_span,
                    ));
                }
                self.note_backing_use(object_expr, property_name);
                let object_operand = self.compile_chain_object(object_expr, FetchMode::Write)?;
                let property_name = self.compile_member_name(property_name)?;
                PathRoot::Property {
                    object_operand,
                    property_name,
                }
            }
            ExprKind::StaticPropertyFetch {
                class_expr,
                property_expr,
            } => {
                let class_reference = self.compile_class_reference(class_expr)?;
                if let ExprKind::VariableVariable(name_expr) = &property_expr.expr_kind {
                    let name_operand = self.compile_expression(name_expr)?;
                    PathRoot::DynamicStaticProperty {
                        class_reference,
                        name_operand,
                    }
                } else {
                    let property_name_index = self.read_static_property_name(property_expr)?;
                    PathRoot::StaticProperty {
                        class_reference,
                        property_name_index,
                    }
                }
            }
            _ => unreachable!("only called for properties"),
        };
        Ok(StoreTarget::Path(ElementPath {
            path_root,
            dimension_items: Vec::new(),
        }))
    }

    /// `isset($object->property)`: calls `__isset` for a magic property.
    pub(super) fn compile_isset_property(
        &mut self,
        isset_expr: &ExprNode,
        result_slot: u32,
    ) -> Result<(), CompileError> {
        let ExprKind::PropertyFetch {
            object_expr,
            property_name,
            ..
        } = &isset_expr.expr_kind
        else {
            unreachable!("only called for properties");
        };
        if has_nullsafe_link(isset_expr) {
            let value_operand = self.compile_chain_expression(isset_expr, FetchMode::Quiet)?;
            self.emit_instruction(Instruction::IssetValue {
                value_operand,
                result_slot,
            });
            return Ok(());
        }
        self.note_backing_use(object_expr, property_name);
        let object_operand = self.compile_chain_object(object_expr, FetchMode::Quiet)?;
        let property_name = self.compile_member_name(property_name)?;
        self.emit_instruction(Instruction::IssetProperty {
            object_operand,
            property_name,
            result_slot,
        });
        Ok(())
    }

    /// The object (or array) a chain link works on. Links are compiled
    /// directly, so they share the chain's `?->` short-circuit.
    pub(super) fn compile_chain_object(
        &mut self,
        object_expr: &ExprNode,
        fetch_mode: FetchMode,
    ) -> Result<Operand, CompileError> {
        match &object_expr.expr_kind {
            ExprKind::PropertyFetch { .. } | ExprKind::MethodCall { .. } => {
                self.compile_chain_link(object_expr, fetch_mode)
            }
            ExprKind::ArrayDim {
                index_expr: Some(_),
                ..
            } => self.compile_chain_link(object_expr, fetch_mode),
            // `$o->list[]->p = 1`.
            ExprKind::ArrayDim {
                index_expr: None,
                array_expr,
            } if fetch_mode == FetchMode::Write && !super::is_globals_variable(array_expr) => {
                self.compile_chain_link(object_expr, fetch_mode)
            }
            ExprKind::Variable(variable_name)
                if fetch_mode != FetchMode::Read && variable_name.get_byte_slice() != b"this" =>
            {
                Ok(Operand::Variable(
                    self.get_variable_slot(variable_name.get_byte_slice()),
                ))
            }
            // `isset(A::$p['k'])`, `A::$p['k'] ?? v`: a typed static
            // property with no value yet is quietly null.
            ExprKind::StaticPropertyFetch {
                class_expr,
                property_expr,
            } if matches!(
                fetch_mode,
                FetchMode::Quiet | FetchMode::IssetCheck | FetchMode::EmptyCheck
            ) =>
            {
                self.compile_static_property_fetch(
                    class_expr,
                    property_expr,
                    FetchMode::Quiet,
                    object_expr,
                )
            }
            _ => self.compile_expression(object_expr),
        }
    }

    /// Compiles a method, a class constant or a property default into the
    /// class.
    fn compile_class_declaration(&mut self, class_decl: &ClassDecl) -> Result<u32, CompileError> {
        let span = class_decl.source_span;
        let class_flavor = match class_decl.class_kind {
            ClassKind::Class => ClassFlavor::Class,
            ClassKind::Interface => ClassFlavor::Interface,
            ClassKind::Trait => ClassFlavor::Trait,
            ClassKind::Enum => ClassFlavor::Enum,
        };
        let is_anonymous = class_decl.class_name.is_none();
        // `extends self`: "Cannot use "self" as class name, as it is
        // reserved" (and "interface name" after `implements`).
        let interface_kind_word = if class_flavor == ClassFlavor::Interface {
            "interface"
        } else {
            "class"
        };
        for (name_node, kind_word) in class_decl
            .parent_name_items
            .iter()
            .map(|name_node| (name_node, interface_kind_word))
            .chain(
                class_decl
                    .interface_name_items
                    .iter()
                    .map(|name_node| (name_node, "interface")),
            )
        {
            let lower_name = name_node.name_text.get_byte_slice().to_ascii_lowercase();
            if name_node.name_kind == NameKind::Unqualified
                && matches!(lower_name.as_slice(), b"self" | b"parent" | b"static")
            {
                return Err(self.make_fatal_error(
                    format!(
                        "Cannot use \"{}\" as {kind_word} name, as it is reserved",
                        String::from_utf8_lossy(name_node.name_text.get_byte_slice())
                    ),
                    name_node.source_span,
                ));
            }
        }
        let parent_name = match class_flavor {
            ClassFlavor::Class => class_decl
                .parent_name_items
                .first()
                .map(|name_node| self.resolve_class_name(name_node)),
            _ => None,
        };
        let class_name = match &class_decl.class_name {
            Some(class_name_node) => {
                let declared_name = class_name_node.name_text.get_byte_slice();
                if matches!(
                    declared_name.to_ascii_lowercase().as_slice(),
                    b"self"
                        | b"parent"
                        | b"static"
                        | b"int"
                        | b"float"
                        | b"bool"
                        | b"string"
                        | b"true"
                        | b"false"
                        | b"null"
                        | b"void"
                        | b"iterable"
                        | b"object"
                        | b"mixed"
                        | b"never"
                        | b"array"
                        | b"callable"
                ) {
                    let kind_word = match class_flavor {
                        ClassFlavor::Class => "class",
                        ClassFlavor::Interface => "interface",
                        ClassFlavor::Trait => "trait",
                        ClassFlavor::Enum => "enum",
                    };
                    return Err(self.make_fatal_error(
                        format!(
                            "Cannot use \"{}\" as a{} {kind_word} name as it is reserved",
                            String::from_utf8_lossy(declared_name),
                            if class_flavor == ClassFlavor::Interface
                                || class_flavor == ClassFlavor::Enum
                            {
                                "n"
                            } else {
                                ""
                            }
                        ),
                        class_name_node.source_span,
                    ));
                }
                self.qualify_declared_name(declared_name)
            }
            // The VM adds `\0file:line$n` when the class is declared.
            // Named after its parent, else its first interface
            // (`Countable@anonymous`), as php-src's
            // `zend_generate_anon_class_name()` does.
            None => {
                let first_interface = class_decl
                    .interface_name_items
                    .first()
                    .map(|name_node| self.resolve_class_name(name_node));
                [
                    parent_name
                        .as_deref()
                        .or(first_interface.as_deref())
                        .unwrap_or(b"class"),
                    b"@anonymous",
                ]
                .concat()
            }
        };
        if is_anonymous {
            for (is_present, modifier_word) in [
                (class_decl.modifier_set.is_abstract, "abstract"),
                (class_decl.modifier_set.is_final, "final"),
            ] {
                if is_present {
                    return Err(self.make_fatal_error(
                        format!("Cannot use the {modifier_word} modifier on an anonymous class"),
                        span,
                    ));
                }
            }
        }
        // Attributes that only apply to classes.
        let target_word = match class_flavor {
            ClassFlavor::Class if class_decl.modifier_set.is_abstract => Some("abstract class"),
            ClassFlavor::Class => None,
            ClassFlavor::Interface => Some("interface"),
            ClassFlavor::Trait => Some("trait"),
            ClassFlavor::Enum => Some("enum"),
        };
        for attribute_node in &class_decl.attribute_items {
            let attribute_name = self.resolve_class_name(&attribute_node.attribute_name);
            let attribute_text = if attribute_name.eq_ignore_ascii_case(b"AllowDynamicProperties")
                && class_flavor != ClassFlavor::Class
            {
                "AllowDynamicProperties"
            } else if attribute_name.eq_ignore_ascii_case(b"Attribute") && target_word.is_some() {
                "Attribute"
            } else {
                continue;
            };
            return Err(self.make_fatal_error(
                format!(
                    "Cannot apply #[\\{attribute_text}] to {} {}",
                    target_word.unwrap_or("class"),
                    String::from_utf8_lossy(&class_name)
                ),
                class_decl
                    .class_name
                    .as_ref()
                    .map_or(span, |class_name_node| class_name_node.source_span),
            ));
        }
        // php-src's `validate_deprecated()`: of class-like declarations,
        // only a trait may be deprecated.
        let has_delayed_validation = class_decl.attribute_items.iter().any(|attribute_node| {
            self.resolve_class_name(&attribute_node.attribute_name)
                .eq_ignore_ascii_case(b"DelayedTargetValidation")
        });
        if class_flavor != ClassFlavor::Trait
            && !has_delayed_validation
            && class_decl.attribute_items.iter().any(|attribute_node| {
                self.resolve_class_name(&attribute_node.attribute_name)
                    .eq_ignore_ascii_case(b"Deprecated")
            })
        {
            let flavor_word = match class_flavor {
                ClassFlavor::Interface => "interface",
                ClassFlavor::Enum => "enum",
                _ => "class",
            };
            return Err(self.make_fatal_error(
                format!(
                    "Cannot apply #[\\Deprecated] to {flavor_word} {}",
                    String::from_utf8_lossy(&class_name)
                ),
                span,
            ));
        }
        let allows_dynamic_properties = class_decl.attribute_items.iter().any(|attribute_node| {
            self.resolve_class_name(&attribute_node.attribute_name)
                .eq_ignore_ascii_case(b"AllowDynamicProperties")
        });
        let interface_name_items = match class_flavor {
            ClassFlavor::Interface => &class_decl.parent_name_items,
            _ => &class_decl.interface_name_items,
        };
        let interface_name_items: Vec<Box<[u8]>> = interface_name_items
            .iter()
            .map(|name_node| self.resolve_class_name(name_node).into())
            .collect();
        let class_text = String::from_utf8_lossy(&class_name).into_owned();
        let enum_backing = match (&class_decl.enum_type, class_flavor) {
            (Some(enum_type), ClassFlavor::Enum) => {
                let type_text = describe_type_node(enum_type).into_bytes();
                match type_text.to_ascii_lowercase().as_slice() {
                    b"int" => Some(EnumBacking::Int),
                    b"string" => Some(EnumBacking::String),
                    _ => {
                        return Err(self.make_fatal_error(
                            format!(
                                "Enum backing type must be int or string, {} given",
                                String::from_utf8_lossy(&type_text)
                            ),
                            span,
                        ));
                    }
                }
            }
            _ => None,
        };
        let class_context = ClassContext {
            class_name: class_name.clone(),
            // A trait's methods run in the class that uses it, which may
            // have a parent.
            has_parent: parent_name.is_some() || class_flavor == ClassFlavor::Trait,
            method_name: Vec::new(),
            is_runtime_name: class_flavor == ClassFlavor::Trait || is_anonymous,
            trait_name: if class_flavor == ClassFlavor::Trait {
                class_name.clone()
            } else {
                Vec::new()
            },
            property_name: Vec::new(),
        };
        let mut compiled_class = CompiledClass {
            class_name: class_name.clone().into(),
            declared_line: self.find_line_number(span),
            class_flavor,
            is_abstract: class_decl.modifier_set.is_abstract,
            is_final: class_decl.modifier_set.is_final,
            allows_dynamic_properties,
            parent_name: parent_name.map(Vec::into_boxed_slice),
            interface_name_items,
            constant_items: Vec::new(),
            property_items: Vec::new(),
            method_items: Vec::new(),
            trait_use_items: Vec::new(),
            enum_backing,
            is_anonymous,
            is_readonly: class_decl.modifier_set.is_readonly,
            end_line: self.find_end_line(span),
            attribute_items: Vec::new(),
            doc_comment: class_decl
                .doc_comment
                .as_ref()
                .map(|comment_text| comment_text.get_byte_slice().into()),
        };
        compiled_class.attribute_items = self.compile_attribute_items(
            &class_decl.attribute_items,
            Some(&class_context),
            super::ATTRIBUTE_TARGET_CLASS,
            0,
        )?;
        if compiled_class.is_readonly && compiled_class.allows_dynamic_properties {
            return Err(self.make_fatal_error(
                format!("Cannot apply #[\\AllowDynamicProperties] to readonly class {class_text}"),
                span,
            ));
        }
        for class_member in &class_decl.member_items {
            match class_member {
                ClassMember::Const {
                    attribute_items,
                    modifier_set,
                    const_type,
                    const_items,
                    source_span,
                } => {
                    let constant_type = match const_type {
                        Some(type_node) => Some(self.compile_member_type(
                            &class_context,
                            type_node,
                            TypePlace::Constant,
                        )?),
                        None => None,
                    };
                    if modifier_set.is_static
                        || modifier_set.is_abstract
                        || modifier_set.is_readonly
                    {
                        return Err(self.make_unsupported_error(
                            "this class constant modifier".to_string(),
                            *source_span,
                        ));
                    }
                    for const_item in const_items {
                        let constant_name = const_item.const_name.name_text.get_byte_slice();
                        if constant_name.eq_ignore_ascii_case(b"class") {
                            return Err(self.make_fatal_error(
                                "A class constant must not be called 'class'; it is reserved for class name fetching".to_string(),
                                const_item.const_name.source_span,
                            ));
                        }
                        self.check_constant_name_free(
                            &compiled_class,
                            constant_name,
                            &class_text,
                            const_item.const_name.source_span,
                        )?;
                        if let Some(constant_type) = &constant_type
                            && let Some(literal_mask) = find_literal_mask(&const_item.value_expr)
                            && constant_type.type_mask & literal_mask == 0
                            && !(literal_mask == TypeDecl::INT_MASK
                                && constant_type.type_mask & TypeDecl::FLOAT_MASK != 0)
                        {
                            let value_word = match literal_mask {
                                TypeDecl::INT_MASK => "int",
                                TypeDecl::FLOAT_MASK => "float",
                                TypeDecl::STRING_MASK => "string",
                                TypeDecl::ARRAY_MASK => "array",
                                TypeDecl::NULL_MASK => "null",
                                _ => "bool",
                            };
                            return Err(self.make_fatal_error(
                                format!(
                                    "Cannot use {value_word} as value for class constant {class_text}::{} of type {}",
                                    String::from_utf8_lossy(constant_name),
                                    self.format_member_type(&class_context, constant_type)
                                ),
                                const_item.value_expr.source_span,
                            ));
                        }
                        let initializer_index =
                            self.compile_initializer(&class_context, &const_item.value_expr)?;
                        compiled_class.constant_items.push(ClassConstantInfo {
                            constant_name: constant_name.into(),
                            visibility: convert_visibility(modifier_set),
                            is_final: modifier_set.is_final,
                            constant_type: constant_type.clone(),
                            deprecation_note: self.read_attribute_notes(attribute_items).0,
                            initializer_index: Some(initializer_index),
                            is_enum_case: false,
                            declared_line: self.find_line_number(const_item.const_name.source_span),
                            attribute_items: self.compile_attribute_items(
                                attribute_items,
                                Some(&class_context),
                                super::ATTRIBUTE_TARGET_CLASS_CONSTANT,
                                0,
                            )?,
                        });
                    }
                }
                ClassMember::EnumCase {
                    attribute_items,
                    case_name,
                    value_expr,
                    source_span,
                } => {
                    let constant_name = case_name.name_text.get_byte_slice();
                    let case_text = String::from_utf8_lossy(constant_name).into_owned();
                    if class_flavor != ClassFlavor::Enum {
                        return Err(self.make_fatal_error(
                            "Case can only be used in enums".to_string(),
                            *source_span,
                        ));
                    }
                    match (value_expr, enum_backing) {
                        (None, Some(_)) => {
                            return Err(self.make_fatal_error(
                                format!(
                                    "Case {case_text} of backed enum {class_text} must have a value"
                                ),
                                *source_span,
                            ));
                        }
                        (Some(_), None) => {
                            return Err(self.make_fatal_error(
                                format!(
                                    "Case {case_text} of non-backed enum {class_text} must not have a value"
                                ),
                                *source_span,
                            ));
                        }
                        _ => {}
                    }
                    self.check_constant_name_free(
                        &compiled_class,
                        constant_name,
                        &class_text,
                        case_name.source_span,
                    )?;
                    let initializer_index = match value_expr {
                        Some(value_expr) => {
                            Some(self.compile_initializer(&class_context, value_expr)?)
                        }
                        None => None,
                    };
                    compiled_class.constant_items.push(ClassConstantInfo {
                        constant_name: constant_name.into(),
                        visibility: MemberVisibility::Public,
                        is_final: true,
                        constant_type: None,
                        deprecation_note: self.read_attribute_notes(attribute_items).0,
                        initializer_index,
                        is_enum_case: true,
                        declared_line: self.find_line_number(*source_span),
                        attribute_items: self.compile_attribute_items(
                            attribute_items,
                            Some(&class_context),
                            super::ATTRIBUTE_TARGET_CLASS_CONSTANT,
                            0,
                        )?,
                    });
                }
                ClassMember::Property {
                    attribute_items,
                    modifier_set,
                    property_type,
                    property_items,
                    source_span,
                    doc_comment,
                } => {
                    let has_hook = property_items
                        .iter()
                        .any(|property_item| !property_item.hook_items.is_empty());
                    if class_flavor == ClassFlavor::Interface && !has_hook {
                        return Err(self.make_fatal_error(
                            "Interfaces may only include hooked properties".to_string(),
                            *source_span,
                        ));
                    }
                    if class_flavor == ClassFlavor::Enum {
                        return Err(self.make_fatal_error(
                            format!("Enum {class_text} cannot include properties"),
                            *source_span,
                        ));
                    }
                    if has_hook && modifier_set.is_static {
                        return Err(self.make_fatal_error(
                            "Cannot declare hooks for static property".to_string(),
                            *source_span,
                        ));
                    }
                    let property_visibility = convert_visibility(modifier_set);
                    let property_error = if class_flavor == ClassFlavor::Interface {
                        if modifier_set.is_final {
                            Some("Property in interface cannot be final")
                        } else if modifier_set.is_abstract {
                            Some(
                                "Property in interface cannot be explicitly abstract. All interface members are implicitly abstract",
                            )
                        } else if property_visibility != MemberVisibility::Public {
                            Some("Property in interface cannot be protected or private")
                        } else {
                            None
                        }
                    } else if modifier_set.is_abstract && !has_hook {
                        Some("Only hooked properties may be declared abstract")
                    } else if modifier_set.is_final
                        && property_visibility == MemberVisibility::Private
                    {
                        Some("Property cannot be both final and private")
                    } else {
                        None
                    };
                    if let Some(property_error) = property_error {
                        return Err(self.make_fatal_error(property_error.to_string(), *source_span));
                    }
                    for (property_index, property_item) in property_items.iter().enumerate() {
                        let property_name = property_item.property_name.name_text.get_byte_slice();
                        self.check_property_name_free(
                            &compiled_class,
                            property_name,
                            &class_text,
                            *source_span,
                        )?;
                        let is_abstract =
                            modifier_set.is_abstract || class_flavor == ClassFlavor::Interface;
                        let (get_hook, set_hook, is_virtual) = self.compile_property_hooks(
                            &class_context,
                            property_name,
                            &property_item.hook_items,
                            is_abstract,
                            property_visibility,
                            property_type.as_ref(),
                        )?;
                        if modifier_set.is_abstract
                            && !get_hook
                                .iter()
                                .chain(set_hook.iter())
                                .any(|hook| hook.is_abstract)
                        {
                            return Err(self.make_fatal_error(
                                format!(
                                    "Abstract property {class_text}::${} must specify at least one abstract hook",
                                    String::from_utf8_lossy(property_name)
                                ),
                                *source_span,
                            ));
                        }
                        let flag_output = self.compile_property_flags(
                            &class_context,
                            &PropertyFlagInput {
                                class_text: &class_text,
                                property_name,
                                type_node: property_type.as_ref(),
                                modifier_set,
                                is_class_readonly: compiled_class.is_readonly,
                                has_hook: !property_item.hook_items.is_empty(),
                                default_expr: property_item.default_value.as_ref(),
                                source_span: *source_span,
                            },
                        )?;
                        let initializer_index = match &property_item.default_value {
                            Some(default_expr) => {
                                Some(self.compile_initializer(&class_context, default_expr)?)
                            }
                            None => None,
                        };
                        compiled_class.property_items.push(ClassPropertyInfo {
                            property_name: property_name.into(),
                            visibility: convert_visibility(modifier_set),
                            is_static: modifier_set.is_static,
                            initializer_index,
                            property_type: flag_output.property_type,
                            is_readonly: flag_output.is_readonly,
                            set_visibility: flag_output.set_visibility,
                            has_override_attribute: self.has_override_attribute(attribute_items),
                            get_hook,
                            set_hook,
                            is_virtual,
                            is_final: modifier_set.is_final,
                            is_abstract,
                            // In `public $a, $b;` the comment is `$a`'s only.
                            doc_comment: doc_comment
                                .as_ref()
                                .filter(|_| property_index == 0)
                                .map(|comment_text| comment_text.get_byte_slice().into()),
                            is_promoted: false,
                            attribute_items: self.compile_attribute_items(
                                attribute_items,
                                Some(&class_context),
                                super::ATTRIBUTE_TARGET_PROPERTY,
                                0,
                            )?,
                        });
                    }
                }
                ClassMember::Method(function_decl) => {
                    let method_name = function_decl.function_name.name_text.get_byte_slice();
                    if class_flavor == ClassFlavor::Enum
                        && ENUM_FORBIDDEN_MAGIC_ITEMS
                            .iter()
                            .any(|magic_name| method_name.eq_ignore_ascii_case(magic_name))
                    {
                        return Err(self.make_fatal_error(
                            format!(
                                "Enum {class_text} cannot include magic method {}",
                                String::from_utf8_lossy(method_name)
                            ),
                            function_decl.source_span,
                        ));
                    }
                    if method_name.eq_ignore_ascii_case(b"__construct") {
                        self.add_promoted_property_items(
                            &class_context,
                            &mut compiled_class,
                            function_decl,
                            &class_text,
                        )?;
                    }
                    let method_info =
                        self.compile_method(&class_context, function_decl, class_flavor)?;
                    self.check_magic_method(&class_text, function_decl, &method_info)?;
                    if compiled_class.method_items.iter().any(|existing_method| {
                        existing_method
                            .method_name
                            .eq_ignore_ascii_case(&method_info.method_name)
                    }) {
                        return Err(self.make_fatal_error(
                            format!(
                                "Cannot redeclare {class_text}::{}()",
                                String::from_utf8_lossy(&method_info.method_name)
                            ),
                            function_decl.source_span,
                        ));
                    }
                    compiled_class.method_items.push(method_info);
                }
                ClassMember::TraitUse {
                    trait_name_items,
                    adaptation_items,
                    source_span,
                } => {
                    if class_flavor == ClassFlavor::Interface {
                        return Err(self.make_fatal_error(
                            format!(
                                "Cannot use traits inside of interfaces. {} is used in {class_text}",
                                trait_name_items
                                    .first()
                                    .map(|name_node| String::from_utf8_lossy(
                                        name_node.name_text.get_byte_slice()
                                    )
                                    .into_owned())
                                    .unwrap_or_default()
                            ),
                            *source_span,
                        ));
                    }
                    let trait_use_info =
                        self.compile_trait_use(trait_name_items, adaptation_items, *source_span)?;
                    compiled_class.trait_use_items.push(trait_use_info);
                }
            }
        }
        if class_flavor == ClassFlavor::Class
            && !compiled_class.is_abstract
            && let Some(abstract_method) = compiled_class
                .method_items
                .iter()
                .find(|method_info| method_info.is_abstract)
        {
            return Err(self.make_fatal_error(
                format!(
                    "Class {class_text} declares abstract method {}() and must therefore be declared abstract",
                    String::from_utf8_lossy(&abstract_method.method_name)
                ),
                span,
            ));
        }
        let mut script_state = self.script_state.borrow_mut();
        script_state.class_items.push(compiled_class);
        Ok((script_state.class_items.len() - 1) as u32)
    }

    /// Compiles a property's hooks, each into a function named
    /// `$name::get` or `$name::set`. Returns them, and whether the
    /// property is virtual (no hook uses `$this->name`).
    fn compile_property_hooks(
        &mut self,
        class_context: &ClassContext,
        property_name: &[u8],
        hook_items: &[PropertyHook],
        is_abstract_property: bool,
        property_visibility: MemberVisibility,
        property_type: Option<&TypeNode>,
    ) -> Result<(Option<PropertyHookInfo>, Option<PropertyHookInfo>, bool), CompileError> {
        if hook_items.is_empty() {
            return Ok((None, None, false));
        }
        let property_text = String::from_utf8_lossy(property_name).into_owned();
        let mut get_hook = None;
        let mut set_hook = None;
        let mut is_backing_used = false;
        for property_hook in hook_items {
            let hook_word = property_hook
                .hook_name
                .name_text
                .get_byte_slice()
                .to_ascii_lowercase();
            let is_set = match hook_word.as_slice() {
                b"get" => false,
                b"set" => true,
                _ => {
                    return Err(self.make_fatal_error(
                        format!(
                            "Unknown hook \"{}\" for property {}::${property_text}, expected \"get\" or \"set\"",
                            String::from_utf8_lossy(property_hook.hook_name.name_text.get_byte_slice()),
                            String::from_utf8_lossy(&class_context.class_name)
                        ),
                        property_hook.source_span,
                    ));
                }
            };
            if (if is_set { &set_hook } else { &get_hook }).is_some() {
                return Err(self.make_fatal_error(
                    format!(
                        "Cannot redeclare property hook \"{}\"",
                        String::from_utf8_lossy(&hook_word)
                    ),
                    property_hook.source_span,
                ));
            }
            if property_hook.by_ref {
                return Err(self.make_unsupported_error(
                    "property hooks that return by reference".to_string(),
                    property_hook.source_span,
                ));
            }
            let hook_modifier_set = &property_hook.modifier_set;
            let modifier_error =
                if let Some(syntax_visibility) = hook_modifier_set.access_visibility {
                    Some(format!(
                        "Cannot use the {} modifier on a property hook",
                        match syntax_visibility {
                            SyntaxVisibility::Public => "public",
                            SyntaxVisibility::Protected => "protected",
                            SyntaxVisibility::Private => "private",
                        }
                    ))
                } else if hook_modifier_set.is_static {
                    Some("Cannot use the static modifier on a property hook".to_string())
                } else if hook_modifier_set.is_readonly {
                    Some("Cannot use the readonly modifier on a property hook".to_string())
                } else {
                    None
                };
            if let Some(modifier_error) = modifier_error {
                return Err(self.make_fatal_error(modifier_error, property_hook.source_span));
            }
            let is_abstract = matches!(property_hook.hook_body, HookBody::Abstract);
            let combination_error =
                if hook_modifier_set.is_final && property_visibility == MemberVisibility::Private {
                    Some("Property hook cannot be both final and private")
                } else if is_abstract && hook_modifier_set.is_final {
                    Some("Property hook cannot be both abstract and final")
                } else if is_abstract && property_visibility == MemberVisibility::Private {
                    Some("Property hook cannot be both abstract and private")
                } else {
                    None
                };
            if let Some(combination_error) = combination_error {
                return Err(
                    self.make_fatal_error(combination_error.to_string(), property_hook.source_span)
                );
            }
            let hook_label = format!(
                "{} hook of property {}::${property_text}",
                if is_set { "set" } else { "get" },
                String::from_utf8_lossy(&class_context.class_name)
            );
            if let Some(param_items) = &property_hook.param_items {
                if !is_set {
                    return Err(self.make_fatal_error(
                        format!("{hook_label} must not have a parameter list"),
                        property_hook.source_span,
                    ));
                }
                if param_items.len() != 1 {
                    return Err(self.make_fatal_error(
                        format!("{hook_label} must accept exactly one parameter"),
                        property_hook.source_span,
                    ));
                }
                let value_param = &param_items[0];
                let param_text = format!(
                    "Parameter ${} of set hook {}::${property_text}",
                    String::from_utf8_lossy(value_param.param_name.name_text.get_byte_slice()),
                    String::from_utf8_lossy(&class_context.class_name)
                );
                let param_error = if value_param.default_value.is_some() {
                    Some("must not have a default value")
                } else if value_param.by_ref {
                    Some("must not be pass-by-reference")
                } else if value_param.is_variadic {
                    Some("must not be variadic")
                } else {
                    None
                };
                if let Some(param_error) = param_error {
                    return Err(self.make_fatal_error(
                        format!("{param_text} {param_error}"),
                        value_param.source_span,
                    ));
                }
            }
            if is_abstract && !is_abstract_property {
                return Err(self.make_fatal_error(
                    "Non-abstract property hook must have a body".to_string(),
                    property_hook.source_span,
                ));
            }
            let hook_span = property_hook.source_span;
            let this_property = ExprNode {
                expr_kind: ExprKind::PropertyFetch {
                    object_expr: Box::new(ExprNode {
                        expr_kind: ExprKind::Variable(ByteString::from("this")),
                        source_span: hook_span,
                    }),
                    property_name: MemberName::Ident(IdentNode {
                        name_text: ByteString::from(&*property_text),
                        source_span: hook_span,
                    }),
                    is_nullsafe: false,
                },
                source_span: hook_span,
            };
            let body_items = match &property_hook.hook_body {
                HookBody::Abstract => None,
                HookBody::Block(body_items) => Some(body_items.clone()),
                // `get => expr;` returns it; `set => expr;` stores it.
                HookBody::Expr(value_expr) if !is_set => Some(vec![StmtNode {
                    stmt_kind: StmtKind::Return(Some(value_expr.clone())),
                    source_span: value_expr.source_span,
                }]),
                HookBody::Expr(value_expr) => Some(vec![StmtNode {
                    stmt_kind: StmtKind::Expr(ExprNode {
                        expr_kind: ExprKind::Assign {
                            target_expr: Box::new(this_property.clone()),
                            value_expr: Box::new(value_expr.clone()),
                        },
                        source_span: value_expr.source_span,
                    }),
                    source_span: value_expr.source_span,
                }]),
            };
            let param_items = match (&property_hook.param_items, is_set) {
                (Some(param_items), _) => param_items.clone(),
                // An abstract `set;` takes the property's type, which
                // reflection shows.
                (None, true) => vec![ParamNode {
                    attribute_items: Vec::new(),
                    modifier_set: ModifierSet::default(),
                    param_type: if is_abstract {
                        property_type.cloned()
                    } else {
                        None
                    },
                    by_ref: false,
                    is_variadic: false,
                    param_name: IdentNode {
                        name_text: ByteString::from("value"),
                        source_span: hook_span,
                    },
                    default_value: None,
                    hook_items: Vec::new(),
                    source_span: hook_span,
                }],
                (None, false) => Vec::new(),
            };
            let hook_name = format!("${property_text}::{}", if is_set { "set" } else { "get" });
            let function_decl = FunctionDecl {
                attribute_items: property_hook.attribute_items.clone(),
                modifier_set: ModifierSet::default(),
                by_ref: false,
                function_name: IdentNode {
                    name_text: ByteString::from(&*hook_name),
                    source_span: property_hook.hook_name.source_span,
                },
                param_items,
                return_type: None,
                body_items,
                doc_comment: None,
                source_span: hook_span,
                is_generator: false,
            };
            let hook_context = ClassContext {
                method_name: hook_name.clone().into_bytes(),
                property_name: property_name.to_vec(),
                ..class_context.clone()
            };
            self.script_state.borrow_mut().is_backing_used = false;
            let function_index = self.compile_function_body(
                &function_decl,
                hook_name.into_bytes().into(),
                Some(hook_context),
            )?;
            is_backing_used |= std::mem::take(&mut self.script_state.borrow_mut().is_backing_used);
            let hook_info = PropertyHookInfo {
                function_index,
                is_abstract,
                is_final: property_hook.modifier_set.is_final,
            };
            if is_set {
                set_hook = Some(hook_info);
            } else {
                get_hook = Some(hook_info);
            }
        }
        Ok((get_hook, set_hook, !is_backing_used))
    }

    /// Notes `$this->name` inside one of `name`'s own hooks: the property
    /// then has storage.
    fn note_backing_use(&self, object_expr: &ExprNode, property_name: &MemberName) {
        let Some(class_context) = &self.class_context else {
            return;
        };
        if class_context.property_name.is_empty() {
            return;
        }
        if let (ExprKind::Variable(variable_name), MemberName::Ident(name_ident)) =
            (&object_expr.expr_kind, property_name)
            && variable_name.get_byte_slice() == b"this"
            && name_ident.name_text.get_byte_slice() == class_context.property_name.as_slice()
        {
            self.script_state.borrow_mut().is_backing_used = true;
        }
    }

    /// "Cannot redefine class constant A::X" when a constant or case of
    /// that name exists.
    fn check_constant_name_free(
        &self,
        compiled_class: &CompiledClass,
        constant_name: &[u8],
        class_text: &str,
        source_span: SourceSpan,
    ) -> Result<(), CompileError> {
        if compiled_class
            .constant_items
            .iter()
            .any(|constant_info| &*constant_info.constant_name == constant_name)
        {
            return Err(self.make_fatal_error(
                format!(
                    "Cannot redefine class constant {class_text}::{}",
                    String::from_utf8_lossy(constant_name)
                ),
                source_span,
            ));
        }
        Ok(())
    }

    /// "Cannot redeclare A::$x" when a property of that name exists.
    fn check_property_name_free(
        &self,
        compiled_class: &CompiledClass,
        property_name: &[u8],
        class_text: &str,
        source_span: SourceSpan,
    ) -> Result<(), CompileError> {
        if compiled_class
            .property_items
            .iter()
            .any(|property_info| &*property_info.property_name == property_name)
        {
            return Err(self.make_fatal_error(
                format!(
                    "Cannot redeclare {class_text}::${}",
                    String::from_utf8_lossy(property_name)
                ),
                source_span,
            ));
        }
        Ok(())
    }

    /// PHP's rules for magic methods' signatures
    /// (`zend_check_magic_method_implementation`): how many arguments,
    /// static or not, and the types they may declare.
    fn check_magic_method(
        &self,
        class_text: &str,
        function_decl: &FunctionDecl,
        method_info: &ClassMethodInfo,
    ) -> Result<(), CompileError> {
        let method_text = String::from_utf8_lossy(&method_info.method_name).into_owned();
        let lower_name = method_text.to_ascii_lowercase();
        // (argument count, whether static is required, argument types,
        // allowed return types); a count of `None` means "any".
        let (argument_count, must_be_static, argument_mask_items, return_mask): (
            Option<usize>,
            Option<bool>,
            &[u32],
            Option<u32>,
        ) = match lower_name.as_str() {
            "__destruct" => (Some(0), Some(false), &[], None),
            "__clone" => (Some(0), Some(false), &[], Some(TypeDecl::VOID_MASK)),
            "__get" => (Some(1), Some(false), &[TypeDecl::STRING_MASK], None),
            "__set" => (
                Some(2),
                Some(false),
                &[TypeDecl::STRING_MASK],
                Some(TypeDecl::VOID_MASK),
            ),
            "__unset" => (
                Some(1),
                Some(false),
                &[TypeDecl::STRING_MASK],
                Some(TypeDecl::VOID_MASK),
            ),
            "__isset" => (
                Some(1),
                Some(false),
                &[TypeDecl::STRING_MASK],
                Some(TypeDecl::BOOL_MASK),
            ),
            "__call" => (
                Some(2),
                Some(false),
                &[TypeDecl::STRING_MASK, TypeDecl::ARRAY_MASK],
                None,
            ),
            "__callstatic" => (
                Some(2),
                Some(true),
                &[TypeDecl::STRING_MASK, TypeDecl::ARRAY_MASK],
                None,
            ),
            "__tostring" => (Some(0), Some(false), &[], Some(TypeDecl::STRING_MASK)),
            "__debuginfo" => (
                Some(0),
                Some(false),
                &[],
                Some(TypeDecl::ARRAY_MASK | TypeDecl::NULL_MASK),
            ),
            "__serialize" => (Some(0), Some(false), &[], Some(TypeDecl::ARRAY_MASK)),
            "__unserialize" => (
                Some(1),
                Some(false),
                &[TypeDecl::ARRAY_MASK],
                Some(TypeDecl::VOID_MASK),
            ),
            "__set_state" => (
                Some(1),
                Some(true),
                &[TypeDecl::ARRAY_MASK],
                Some(TypeDecl::OBJECT_MASK),
            ),
            "__sleep" => (Some(0), Some(false), &[], Some(TypeDecl::ARRAY_MASK)),
            "__wakeup" => (Some(0), Some(false), &[], Some(TypeDecl::VOID_MASK)),
            "__construct" | "__invoke" => (None, Some(false), &[], None),
            _ => return Ok(()),
        };
        let span = function_decl.source_span;
        let make_error = |error_message: String| self.make_fatal_error(error_message, span);
        let compiled_function =
            self.script_state.borrow().function_items[method_info.function_index as usize].clone();
        let parameter_items = &compiled_function.parameter_items;
        if let Some(argument_count) = argument_count
            && parameter_items.len() != argument_count
        {
            return Err(make_error(if argument_count == 0 {
                format!("Method {class_text}::{method_text}() cannot take arguments")
            } else {
                format!(
                    "Method {class_text}::{method_text}() must take exactly {argument_count} argument{}",
                    if argument_count == 1 { "" } else { "s" }
                )
            }));
        }
        match must_be_static {
            Some(true) if !method_info.is_static => {
                return Err(make_error(format!(
                    "Method {class_text}::{method_text}() must be static"
                )));
            }
            Some(false) if method_info.is_static => {
                return Err(make_error(format!(
                    "Method {class_text}::{method_text}() cannot be static"
                )));
            }
            _ => {}
        }
        if argument_count.is_some()
            && parameter_items
                .iter()
                .any(|parameter_info| parameter_info.is_by_reference)
        {
            return Err(make_error(format!(
                "Method {class_text}::{method_text}() cannot take arguments by reference"
            )));
        }
        for (parameter_position, required_mask) in argument_mask_items.iter().enumerate() {
            let Some(parameter_info) = parameter_items.get(parameter_position) else {
                continue;
            };
            if let Some(parameter_type) = &parameter_info.parameter_type
                && parameter_type.type_mask & required_mask == 0
            {
                return Err(make_error(format!(
                    "{class_text}::{method_text}(): Parameter #{} (${}) must be of type {} when declared",
                    parameter_position + 1,
                    String::from_utf8_lossy(&parameter_info.parameter_name),
                    if *required_mask == TypeDecl::STRING_MASK {
                        "string"
                    } else {
                        "array"
                    }
                )));
            }
        }
        if let (Some(return_mask), Some(return_type)) =
            (return_mask, &compiled_function.return_type)
            && return_type.type_mask & TypeDecl::NEVER_MASK == 0
        {
            let extra_mask = return_type.type_mask
                & !return_mask
                & !TypeDecl::MIXED_FLAG
                & !TypeDecl::STATIC_MASK;
            let has_class = !return_type.class_items.is_empty()
                || return_type.type_mask & TypeDecl::STATIC_MASK != 0;
            if extra_mask != 0 || (has_class && return_mask != TypeDecl::OBJECT_MASK) {
                let required_text = TypeDecl {
                    type_mask: return_mask,
                    class_items: Vec::new(),
                }
                .format_type(&|class_name| String::from_utf8_lossy(class_name).into_owned());
                return Err(make_error(format!(
                    "{class_text}::{method_text}(): Return type must be {required_text} when declared"
                )));
            }
        }
        Ok(())
    }

    /// Whether the attributes include `#[\Override]`.
    fn has_override_attribute(
        &self,
        attribute_items: &[nphp_syntax::syntax_tree::AttributeNode],
    ) -> bool {
        attribute_items.iter().any(|attribute_node| {
            self.resolve_class_name(&attribute_node.attribute_name)
                .eq_ignore_ascii_case(b"Override")
        })
    }

    /// A type written on a class member (`self` there is the class).
    pub(super) fn compile_member_type(
        &mut self,
        class_context: &ClassContext,
        type_node: &TypeNode,
        type_place: TypePlace,
    ) -> Result<TypeDecl, CompileError> {
        let saved_context = self.class_context.replace(class_context.clone());
        let type_result = self.compile_type_decl(type_node, type_place);
        self.class_context = saved_context;
        type_result
    }

    /// A property's type, whether it is readonly and its set visibility,
    /// with PHP's checks on them.
    fn compile_property_flags(
        &mut self,
        class_context: &ClassContext,
        flag_input: &PropertyFlagInput<'_>,
    ) -> Result<PropertyFlagOutput, CompileError> {
        let class_text = flag_input.class_text;
        let property_text = String::from_utf8_lossy(flag_input.property_name).into_owned();
        let source_span = flag_input.source_span;
        let modifier_set = flag_input.modifier_set;
        let mut type_context = class_context.clone();
        type_context.property_name = flag_input.property_name.to_vec();
        let property_type = match flag_input.type_node {
            Some(type_node) => {
                Some(self.compile_member_type(&type_context, type_node, TypePlace::Property)?)
            }
            None => None,
        };
        let is_readonly = modifier_set.is_readonly || flag_input.is_class_readonly;
        let property_error = if is_readonly && property_type.is_none() {
            Some(format!(
                "Readonly property {class_text}::${property_text} must have type"
            ))
        } else if is_readonly && modifier_set.is_static {
            Some(format!(
                "Static property {class_text}::${property_text} cannot be readonly"
            ))
        } else if is_readonly && flag_input.default_expr.is_some() {
            Some(format!(
                "Readonly property {class_text}::${property_text} cannot have default value"
            ))
        } else if is_readonly && flag_input.has_hook {
            Some("Hooked properties cannot be readonly".to_string())
        } else if modifier_set.set_visibility.is_some() && modifier_set.is_static {
            Some("Static property may not have asymmetric visibility".to_string())
        } else if modifier_set.set_visibility.is_some() && property_type.is_none() {
            Some(format!(
                "Property with asymmetric visibility {class_text}::${property_text} must have type"
            ))
        } else {
            None
        };
        if let Some(property_error) = property_error {
            return Err(self.make_fatal_error(property_error, source_span));
        }
        let get_visibility = convert_visibility(modifier_set);
        let explicit_set = modifier_set
            .set_visibility
            .map(|set_visibility| match set_visibility {
                SyntaxVisibility::Public => MemberVisibility::Public,
                SyntaxVisibility::Protected => MemberVisibility::Protected,
                SyntaxVisibility::Private => MemberVisibility::Private,
            });
        if let Some(explicit_set) = explicit_set
            && get_visibility_rank(explicit_set) > get_visibility_rank(get_visibility)
        {
            return Err(self.make_fatal_error(
                format!(
                    "Visibility of property {class_text}::${property_text} must not be weaker than set visibility"
                ),
                source_span,
            ));
        }
        // A public readonly property is implicitly `protected(set)`.
        let set_visibility = explicit_set.or_else(|| {
            is_readonly.then_some(if get_visibility == MemberVisibility::Public {
                MemberVisibility::Protected
            } else {
                get_visibility
            })
        });
        if let (Some(property_type), Some(default_expr)) = (&property_type, flag_input.default_expr)
            && let Some(literal_mask) = find_literal_mask(default_expr)
        {
            let type_text = self.format_member_type(class_context, property_type);
            let is_allowed = property_type.type_mask & literal_mask != 0
                || (literal_mask == TypeDecl::INT_MASK
                    && property_type.type_mask & TypeDecl::FLOAT_MASK != 0);
            if !is_allowed {
                let error_message = if literal_mask == TypeDecl::NULL_MASK {
                    format!(
                        "Default value for property of type {type_text} may not be null. Use the nullable type ?{type_text} to allow null default value"
                    )
                } else {
                    let value_word = match literal_mask {
                        TypeDecl::INT_MASK => "int",
                        TypeDecl::FLOAT_MASK => "float",
                        TypeDecl::STRING_MASK => "string",
                        TypeDecl::ARRAY_MASK => "array",
                        _ => "bool",
                    };
                    format!(
                        "Cannot use {value_word} as default value for property {class_text}::${property_text} of type {type_text}"
                    )
                };
                return Err(self.make_fatal_error(error_message, default_expr.source_span));
            }
        }
        Ok(PropertyFlagOutput {
            property_type,
            is_readonly,
            set_visibility,
        })
    }

    /// A member's type as PHP writes it in compile errors (`self` is the
    /// class name).
    fn format_member_type(&self, class_context: &ClassContext, type_decl: &TypeDecl) -> String {
        type_decl.format_type(&|class_name| {
            if class_name == b"self" {
                String::from_utf8_lossy(&class_context.class_name).into_owned()
            } else {
                String::from_utf8_lossy(class_name).into_owned()
            }
        })
    }

    /// The properties a constructor declares by promotion
    /// (`function __construct(public $x)`).
    fn add_promoted_property_items(
        &mut self,
        class_context: &ClassContext,
        compiled_class: &mut CompiledClass,
        function_decl: &FunctionDecl,
        class_text: &str,
    ) -> Result<(), CompileError> {
        let is_abstract = function_decl.modifier_set.is_abstract
            || compiled_class.class_flavor == ClassFlavor::Interface;
        for param_node in &function_decl.param_items {
            // A parameter with hooks is promoted even without `public`.
            if param_node.modifier_set.is_empty() && param_node.hook_items.is_empty() {
                continue;
            }
            if is_abstract {
                return Err(self.make_fatal_error(
                    "Cannot declare promoted property in an abstract constructor".to_string(),
                    param_node.source_span,
                ));
            }
            if param_node.is_variadic {
                return Err(self.make_fatal_error(
                    "Cannot declare variadic promoted property".to_string(),
                    param_node.source_span,
                ));
            }
            let property_name = param_node.param_name.name_text.get_byte_slice();
            self.check_property_name_free(
                compiled_class,
                property_name,
                class_text,
                param_node.source_span,
            )?;
            let (get_hook, set_hook, _) = self.compile_property_hooks(
                class_context,
                property_name,
                &param_node.hook_items,
                false,
                convert_visibility(&param_node.modifier_set),
                param_node.param_type.as_ref(),
            )?;
            let flag_output = self.compile_property_flags(
                class_context,
                &PropertyFlagInput {
                    class_text,
                    property_name,
                    type_node: param_node.param_type.as_ref(),
                    modifier_set: &param_node.modifier_set,
                    is_class_readonly: compiled_class.is_readonly,
                    has_hook: !param_node.hook_items.is_empty(),
                    default_expr: None,
                    source_span: param_node.source_span,
                },
            )?;
            compiled_class.property_items.push(ClassPropertyInfo {
                property_name: property_name.into(),
                visibility: convert_visibility(&param_node.modifier_set),
                is_static: false,
                initializer_index: None,
                property_type: flag_output.property_type,
                is_readonly: flag_output.is_readonly,
                set_visibility: flag_output.set_visibility,
                has_override_attribute: self.has_override_attribute(&param_node.attribute_items),
                get_hook,
                set_hook,
                // A promoted property is assigned, so it has storage.
                is_virtual: false,
                is_final: param_node.modifier_set.is_final,
                is_abstract: false,
                doc_comment: None,
                is_promoted: true,
                attribute_items: self.compile_attribute_items(
                    &param_node.attribute_items,
                    Some(class_context),
                    super::ATTRIBUTE_TARGET_PROPERTY,
                    super::ATTRIBUTE_TARGET_PARAMETER,
                )?,
            });
        }
        Ok(())
    }

    /// `use A, B { A::f insteadof B; f as g; }`.
    fn compile_trait_use(
        &self,
        trait_name_items: &[NameNode],
        adaptation_items: &[TraitAdaptation],
        use_span: SourceSpan,
    ) -> Result<TraitUseInfo, CompileError> {
        let rule_items = adaptation_items
            .iter()
            .map(|adaptation_item| -> Result<TraitRule, CompileError> {
                Ok(match adaptation_item {
                TraitAdaptation::Alias {
                    trait_name,
                    method_name,
                    alias_modifier_set,
                    alias_name,
                } => {
                    if alias_modifier_set.is_readonly {
                        return Err(self.make_fatal_error(
                            "Cannot use the readonly modifier on a method".to_string(),
                            use_span,
                        ));
                    }
                    for (is_present, modifier_word) in [
                        (alias_modifier_set.is_static, "static"),
                        (alias_modifier_set.is_abstract, "abstract"),
                    ] {
                        if is_present {
                            return Err(self.make_fatal_error(
                                format!(
                                    "Cannot use \"{modifier_word}\" as method modifier in trait alias"
                                ),
                                use_span,
                            ));
                        }
                    }
                    TraitRule::Alias {
                        trait_name: trait_name
                            .as_ref()
                            .map(|name_node| self.resolve_class_name(name_node).into()),
                        method_name: method_name.name_text.get_byte_slice().into(),
                        alias_name: alias_name
                            .as_ref()
                            .map(|alias_node| alias_node.name_text.get_byte_slice().into()),
                        alias_visibility: alias_modifier_set
                            .access_visibility
                            .map(|_| convert_visibility(alias_modifier_set)),
                        is_final: alias_modifier_set.is_final,
                    }
                }
                TraitAdaptation::Precedence {
                    trait_name,
                    method_name,
                    insteadof_items,
                } => TraitRule::Exclude {
                    trait_name: self.resolve_class_name(trait_name).into(),
                    method_name: method_name.name_text.get_byte_slice().into(),
                    excluded_trait_items: insteadof_items
                        .iter()
                        .map(|name_node| self.resolve_class_name(name_node).into())
                        .collect(),
                },
            })
            })
            .collect::<Result<Vec<_>, CompileError>>()?;
        Ok(TraitUseInfo {
            trait_name_items: trait_name_items
                .iter()
                .map(|name_node| self.resolve_class_name(name_node).into())
                .collect(),
            rule_items,
        })
    }

    fn compile_method(
        &mut self,
        class_context: &ClassContext,
        function_decl: &FunctionDecl,
        class_flavor: ClassFlavor,
    ) -> Result<ClassMethodInfo, CompileError> {
        let span = function_decl.source_span;
        let modifier_set = &function_decl.modifier_set;
        let method_name = function_decl.function_name.name_text.get_byte_slice();
        let method_text = format!(
            "{}::{}",
            String::from_utf8_lossy(&class_context.class_name),
            String::from_utf8_lossy(method_name)
        );
        let visibility = convert_visibility(modifier_set);
        let mut is_abstract = modifier_set.is_abstract;
        if class_flavor == ClassFlavor::Interface {
            if visibility != MemberVisibility::Public {
                return Err(self.make_fatal_error(
                    format!("Access type for interface method {method_text}() must be public"),
                    span,
                ));
            }
            if modifier_set.is_final {
                return Err(self.make_fatal_error(
                    format!("Interface method {method_text}() must not be final"),
                    span,
                ));
            }
            is_abstract = true;
        }
        let has_body = function_decl.body_items.is_some();
        let kind_word = if class_flavor == ClassFlavor::Interface {
            "Interface"
        } else {
            "Abstract"
        };
        if is_abstract && class_flavor == ClassFlavor::Enum {
            return Err(self.make_fatal_error(
                format!("Enum method {method_text}() must not be abstract"),
                span,
            ));
        }
        if is_abstract && class_context.is_runtime_name && class_context.trait_name.is_empty() {
            return Err(self.make_fatal_error(
                format!(
                    "Anonymous class method {}() must not be abstract",
                    String::from_utf8_lossy(method_name)
                ),
                span,
            ));
        }
        if is_abstract {
            // A trait's abstract method may be private.
            if visibility == MemberVisibility::Private && class_flavor != ClassFlavor::Trait {
                return Err(self.make_fatal_error(
                    format!("{kind_word} function {method_text}() cannot be declared private"),
                    span,
                ));
            }
            if has_body {
                return Err(self.make_fatal_error(
                    format!("{kind_word} function {method_text}() cannot contain body"),
                    span,
                ));
            }
        } else if !has_body {
            return Err(self.make_fatal_error(
                format!("Non-abstract method {method_text}() must contain body"),
                span,
            ));
        }
        if modifier_set.is_final
            && visibility == MemberVisibility::Private
            && !method_name.eq_ignore_ascii_case(b"__construct")
        {
            let line_number = self.find_line_number(span);
            self.script_state
                .borrow_mut()
                .compile_diagnostic_items
                .push(CompileDiagnostic {
                is_deprecation: false,
                diagnostic_message:
                    "Private methods cannot be final as they are never overridden by other classes"
                        .to_string(),
                line_number,
            });
        }
        let method_context = ClassContext {
            method_name: method_name.to_vec(),
            ..class_context.clone()
        };
        let function_index =
            self.compile_function_body(function_decl, method_name.into(), Some(method_context))?;
        let has_override_attribute = self.has_override_attribute(&function_decl.attribute_items);
        Ok(ClassMethodInfo {
            method_name: method_name.into(),
            function_index,
            visibility,
            is_static: modifier_set.is_static,
            is_abstract,
            is_final: modifier_set.is_final,
            has_override_attribute,
        })
    }

    /// A function that computes a class constant or a property default.
    fn compile_initializer(
        &mut self,
        class_context: &ClassContext,
        value_expr: &ExprNode,
    ) -> Result<u32, CompileError> {
        self.check_constant_expression(value_expr)?;
        let mut function_compiler = FunctionCompiler::create_compiler(
            self.line_index,
            self.source_code,
            self.script_path,
            self.script_state,
            Box::default(),
        );
        function_compiler.class_context = Some(class_context.clone());
        function_compiler.compiled_function.is_initializer = true;
        function_compiler.current_line = self.find_line_number(value_expr.source_span);
        function_compiler.compiled_function.declared_line = function_compiler.current_line;
        let value_operand = function_compiler.compile_expression(value_expr)?;
        function_compiler.emit_instruction(Instruction::Return {
            value_operand: Some(value_operand),
        });
        let mut script_state = self.script_state.borrow_mut();
        script_state
            .function_items
            .push(function_compiler.compiled_function);
        Ok((script_state.function_items.len() - 1) as u32)
    }

    /// Class constants and property defaults must be constant
    /// expressions: literals, constants, arrays and operators.
    pub(super) fn check_constant_expression(
        &self,
        value_expr: &ExprNode,
    ) -> Result<(), CompileError> {
        let make_invalid_error = || {
            self.make_fatal_error(
                "Constant expression contains invalid operations".to_string(),
                value_expr.source_span,
            )
        };
        match &value_expr.expr_kind {
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::String(_)
            | ExprKind::Name(_)
            | ExprKind::MagicConst(_) => Ok(()),
            ExprKind::ClassConstFetch {
                class_expr,
                const_name,
            } => {
                let ExprKind::Name(name_node) = &class_expr.expr_kind else {
                    return Err(make_invalid_error());
                };
                if name_node.name_kind == NameKind::Unqualified
                    && name_node.name_text.matches_ignoring_case("static")
                {
                    return Err(self.make_fatal_error(
                        "\"static::\" is not allowed in compile-time constants".to_string(),
                        value_expr.source_span,
                    ));
                }
                match const_name {
                    MemberName::Ident(_) => Ok(()),
                    MemberName::Expr(_) => Err(make_invalid_error()),
                }
            }
            ExprKind::Array { array_items, .. } => {
                for array_item in array_items.iter().flatten() {
                    if array_item.by_ref {
                        return Err(make_invalid_error());
                    }
                    if let Some(key_expr) = &array_item.key_expr {
                        self.check_constant_expression(key_expr)?;
                    }
                    self.check_constant_expression(&array_item.value_expr)?;
                }
                Ok(())
            }
            ExprKind::Unary { operand_expr, .. } => self.check_constant_expression(operand_expr),
            ExprKind::Binary {
                binary_op,
                left_expr,
                right_expr,
            } => {
                if *binary_op == BinaryOp::Pipe {
                    return Err(make_invalid_error());
                }
                self.check_constant_expression(left_expr)?;
                self.check_constant_expression(right_expr)
            }
            ExprKind::Ternary {
                condition_expr,
                then_expr,
                else_expr,
            } => {
                self.check_constant_expression(condition_expr)?;
                if let Some(then_expr) = then_expr {
                    self.check_constant_expression(then_expr)?;
                }
                self.check_constant_expression(else_expr)
            }
            ExprKind::ArrayDim {
                array_expr,
                index_expr: Some(index_expr),
            } => {
                self.check_constant_expression(array_expr)?;
                self.check_constant_expression(index_expr)
            }
            ExprKind::PropertyFetch {
                object_expr,
                property_name: MemberName::Ident(_),
                ..
            } => self.check_constant_expression(object_expr),
            ExprKind::New { .. } => Err(self.make_fatal_error(
                "New expressions are not supported in this context".to_string(),
                value_expr.source_span,
            )),
            // PHP 8.5: static closures and `f(...)` are constant.
            ExprKind::Closure(closure_node) => {
                if !closure_node.is_static {
                    return Err(self.make_fatal_error(
                        "Closures in constant expressions must be static".to_string(),
                        value_expr.source_span,
                    ));
                }
                if !closure_node.use_items.is_empty() {
                    return Err(self.make_fatal_error(
                        "Cannot use(...) variables in constant expression".to_string(),
                        value_expr.source_span,
                    ));
                }
                Ok(())
            }
            ExprKind::Call {
                callee_expr,
                arg_items: ArgItemList::FirstClassCallable,
            } if matches!(callee_expr.expr_kind, ExprKind::Name(_)) => Ok(()),
            ExprKind::StaticCall {
                arg_items: ArgItemList::FirstClassCallable,
                ..
            } => Ok(()),
            _ => Err(make_invalid_error()),
        }
    }

    /// One link of a `->` / `[...]` chain; see
    /// [`Self::compile_chain_expression`].
    fn compile_chain_link(
        &mut self,
        link_expr: &ExprNode,
        fetch_mode: FetchMode,
    ) -> Result<Operand, CompileError> {
        let span = link_expr.source_span;
        match &link_expr.expr_kind {
            ExprKind::PropertyFetch {
                object_expr,
                property_name,
                is_nullsafe,
            } => {
                if *is_nullsafe && fetch_mode == FetchMode::Write {
                    return Err(self.make_fatal_error(
                        "Can't use nullsafe operator in write context".to_string(),
                        span,
                    ));
                }
                self.note_backing_use(object_expr, property_name);
                let object_operand = self.compile_chain_object(object_expr, fetch_mode)?;
                if *is_nullsafe {
                    self.emit_nullsafe_jump(object_operand, fetch_mode != FetchMode::Read);
                }
                let property_name = self.compile_member_name(property_name)?;
                self.current_line = self.find_line_number(span);
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::FetchProperty {
                    object_operand,
                    property_name,
                    fetch_mode,
                    result_slot,
                });
                Ok(Operand::Temporary(result_slot))
            }
            ExprKind::MethodCall { .. } => {
                let result_slot = self.allocate_temporary();
                self.compile_method_call(link_expr, Some(result_slot))?;
                Ok(Operand::Temporary(result_slot))
            }
            // `$GLOBALS['x']` reads the global variable `$x`.
            ExprKind::ArrayDim {
                array_expr,
                index_expr,
            } if super::is_globals_variable(array_expr) => {
                let Some(index_expr) = index_expr else {
                    return Err(
                        self.make_fatal_error("Cannot append to $GLOBALS".to_string(), span)
                    );
                };
                let name_operand = self.compile_expression(index_expr)?;
                self.current_line = self.find_line_number(span);
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::FetchVariableVariable {
                    name_operand,
                    is_quiet: !matches!(fetch_mode, FetchMode::Read | FetchMode::Destructure),
                    is_name_quiet: false,
                    is_global_lookup: true,
                    result_slot,
                });
                Ok(Operand::Temporary(result_slot))
            }
            ExprKind::ArrayDim {
                array_expr,
                index_expr,
            } => {
                let Some(index_expr) = index_expr else {
                    if fetch_mode != FetchMode::Write {
                        return Err(
                            self.make_fatal_error("Cannot use [] for reading".to_string(), span)
                        );
                    }
                    // `$o->list[]->p = 1`: php-src's `FETCH_DIM_W` without
                    // a key.
                    let container_operand = self.compile_chain_object(array_expr, fetch_mode)?;
                    self.current_line = self.find_line_number(span);
                    let result_slot = self.allocate_temporary();
                    self.emit_instruction(Instruction::FetchAppendDimension {
                        container_operand,
                        result_slot,
                    });
                    return Ok(Operand::Temporary(result_slot));
                };
                let container_operand = self.compile_chain_object(array_expr, fetch_mode)?;
                let key_operand = self.compile_expression(index_expr)?;
                self.current_line = self.find_line_number(span);
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::FetchDimension {
                    container_operand,
                    key_operand,
                    fetch_mode,
                    result_slot,
                });
                Ok(Operand::Temporary(result_slot))
            }
            _ => self.compile_expression(link_expr),
        }
    }

    /// `?->`: when the object is null, the chain gives null and the rest
    /// of it is skipped.
    fn emit_nullsafe_jump(&mut self, value_operand: Operand, is_quiet: bool) {
        let (result_slot, _) = *self
            .nullsafe_jump_stack
            .last()
            .expect("a chain with ?-> opens a short-circuit scope");
        let jump_index = self.emit_instruction(Instruction::JumpIfNull {
            value_operand,
            result_slot,
            end_index: 0,
            is_quiet,
        });
        self.nullsafe_jump_stack
            .last_mut()
            .expect("checked above")
            .1
            .push(jump_index);
    }

    /// `Foo`, `self`, `parent`, `static`, or an expression (`$className`,
    /// `$object`).
    fn compile_class_reference(
        &mut self,
        class_expr: &ExprNode,
    ) -> Result<ClassReference, CompileError> {
        let ExprKind::Name(name_node) = &class_expr.expr_kind else {
            return Ok(ClassReference::Dynamic(
                self.compile_expression(class_expr)?,
            ));
        };
        if is_special_class_name(name_node) {
            let lower_name = name_node.name_text.get_byte_slice().to_ascii_lowercase();
            let keyword_text = String::from_utf8_lossy(&lower_name).into_owned();
            match &self.class_context {
                // At a file's top level, the scope is known when the code
                // runs (an included file runs in the includer's scope); a
                // closure can be bound to a class later.
                None if self.is_main_function || self.is_closure => {}
                None => {
                    return Err(self.make_fatal_error(
                        format!("Cannot use \"{keyword_text}\" when no class scope is active"),
                        class_expr.source_span,
                    ));
                }
                Some(class_context) if lower_name == b"parent" && !class_context.has_parent => {
                    return Err(self.make_fatal_error(
                        "Cannot use \"parent\" when current class scope has no parent".to_string(),
                        class_expr.source_span,
                    ));
                }
                Some(_) => {}
            }
            return Ok(match lower_name.as_slice() {
                b"self" => ClassReference::SelfClass,
                b"parent" => ClassReference::ParentClass,
                _ => ClassReference::StaticClass,
            });
        }
        let class_name = self.resolve_class_name(name_node);
        Ok(ClassReference::Named(self.add_constant_index(
            ConstantValue::String(class_name.into()),
        )))
    }

    /// The full name of a class used here: `use` imports apply to the
    /// first part of the name, otherwise the namespace is prepended.
    pub(super) fn resolve_class_name(&self, name_node: &NameNode) -> Vec<u8> {
        let name_bytes = name_node.name_text.get_byte_slice();
        let script_state = self.script_state.borrow();
        let name_context = &script_state.name_context;
        let prefix_namespace = |rest_name: &[u8]| -> Vec<u8> {
            if name_context.namespace_name.is_empty() {
                rest_name.to_vec()
            } else {
                [name_context.namespace_name.as_slice(), b"\\", rest_name].concat()
            }
        };
        match name_node.name_kind {
            NameKind::FullyQualified => name_bytes[1..].to_vec(),
            NameKind::Relative => {
                prefix_namespace(name_bytes.get(b"namespace\\".len()..).unwrap_or_default())
            }
            NameKind::Qualified | NameKind::Unqualified => {
                let split_index = name_bytes
                    .iter()
                    .position(|name_byte| *name_byte == b'\\')
                    .unwrap_or(name_bytes.len());
                let (first_segment, rest_name) = name_bytes.split_at(split_index);
                match name_context
                    .class_import_map
                    .get(&first_segment.to_ascii_lowercase())
                {
                    Some(imported_name) => [imported_name.as_slice(), rest_name].concat(),
                    None => prefix_namespace(name_bytes),
                }
            }
        }
    }

    /// `$o->{1}()`: a method name written as a literal must be a string.
    fn check_method_name(&self, method_name: &MemberName) -> Result<(), CompileError> {
        let MemberName::Expr(name_expr) = method_name else {
            return Ok(());
        };
        let is_invalid = match &name_expr.expr_kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Array { .. } => true,
            ExprKind::Name(name_node) => matches!(
                name_node
                    .name_text
                    .get_byte_slice()
                    .to_ascii_lowercase()
                    .as_slice(),
                b"true" | b"false" | b"null"
            ),
            _ => false,
        };
        if is_invalid {
            return Err(self.make_fatal_error(
                "Method name must be a string".to_string(),
                name_expr.source_span,
            ));
        }
        Ok(())
    }

    fn compile_member_name(
        &mut self,
        member_name: &MemberName,
    ) -> Result<MemberNameOperand, CompileError> {
        Ok(match member_name {
            MemberName::Ident(ident_node) => MemberNameOperand::Constant(self.add_constant_index(
                ConstantValue::String(ident_node.name_text.get_byte_slice().into()),
            )),
            MemberName::Expr(name_expr) => {
                MemberNameOperand::Dynamic(self.compile_expression(name_expr)?)
            }
        })
    }

    fn read_static_property_name(&mut self, property_expr: &ExprNode) -> Result<u32, CompileError> {
        match &property_expr.expr_kind {
            ExprKind::Variable(property_name) => Ok(self
                .add_constant_index(ConstantValue::String(property_name.get_byte_slice().into()))),
            _ => Err(self.make_unsupported_error(
                "dynamic static property names".to_string(),
                property_expr.source_span,
            )),
        }
    }
}

/// Whether a chain has a `?->` link (stopping at the first link that
/// isn't `->`, `?->`, a method call or `[...]`).
pub(super) fn has_nullsafe_link(chain_expr: &ExprNode) -> bool {
    match &chain_expr.expr_kind {
        ExprKind::PropertyFetch {
            object_expr,
            is_nullsafe,
            ..
        }
        | ExprKind::MethodCall {
            object_expr,
            is_nullsafe,
            ..
        } => *is_nullsafe || has_nullsafe_link(object_expr),
        ExprKind::ArrayDim { array_expr, .. } => has_nullsafe_link(array_expr),
        _ => false,
    }
}

/// `self`, `parent` or `static`.
fn is_special_class_name(name_node: &NameNode) -> bool {
    name_node.name_kind == NameKind::Unqualified
        && matches!(
            name_node
                .name_text
                .get_byte_slice()
                .to_ascii_lowercase()
                .as_slice(),
            b"self" | b"parent" | b"static"
        )
}

/// A member's visibility; public when none is written.
fn convert_visibility(modifier_set: &ModifierSet) -> MemberVisibility {
    match modifier_set.access_visibility {
        None | Some(SyntaxVisibility::Public) => MemberVisibility::Public,
        Some(SyntaxVisibility::Protected) => MemberVisibility::Protected,
        Some(SyntaxVisibility::Private) => MemberVisibility::Private,
    }
}

/// A type as PHP writes it in messages: `int`, `?int`, `string|int`.
fn describe_type_node(type_node: &TypeNode) -> String {
    match type_node {
        TypeNode::Named(name_node) => {
            String::from_utf8_lossy(name_node.name_text.get_byte_slice()).into_owned()
        }
        TypeNode::Nullable(inner_type) => format!("?{}", describe_type_node(inner_type)),
        TypeNode::Union(type_items) => {
            // Built-in types come in php-src's order (`string|int`).
            const TYPE_ORDER_ITEMS: &[&str] = &[
                "object", "array", "string", "int", "float", "iterable", "bool", "false", "true",
                "void", "null", "never", "mixed",
            ];
            let mut type_text_items: Vec<String> =
                type_items.iter().map(describe_type_node).collect();
            type_text_items.sort_by_key(|type_text| {
                TYPE_ORDER_ITEMS
                    .iter()
                    .position(|ordered_name| type_text.eq_ignore_ascii_case(ordered_name))
                    .map_or(0, |order_position| order_position + 1)
            });
            type_text_items.join("|")
        }
        TypeNode::Intersection(type_items) => type_items
            .iter()
            .map(describe_type_node)
            .collect::<Vec<_>>()
            .join("&"),
    }
}
