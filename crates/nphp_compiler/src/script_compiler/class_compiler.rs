//! Classes: their declarations, and the expressions that work with
//! objects (`new`, `->`, `::`, `instanceof`, `clone`).
//!
//! A class compiles to a [`CompiledClass`]: its methods are ordinary
//! compiled functions, and each class constant and property default is a
//! small *initializer* function that the VM runs the first time the value
//! is needed (as php-src evaluates them when a class is first used).

use nphp_syntax::syntax_tree::{
    ArgItemList, BinaryOp, ClassDecl, ClassKind, ClassMember, ExprKind, ExprNode, FunctionDecl,
    MemberName, MemberVisibility as SyntaxVisibility, ModifierSet, NameKind, NameNode, NewClass,
};

use super::{CompileError, FunctionCompiler};
use crate::bytecode::{
    ClassConstantInfo, ClassFlavor, ClassMethodInfo, ClassPropertyInfo, ClassReference,
    CompileDiagnostic, CompiledClass, ConstantValue, ElementPath, FetchMode, Instruction,
    MemberNameOperand, MemberVisibility, Operand, PathRoot, StoreTarget,
};

/// The class whose code is being compiled, for `self`, `parent`,
/// `__CLASS__` and `__METHOD__`.
#[derive(Debug, Clone, Default)]
pub(super) struct ClassContext {
    pub(super) class_name: Vec<u8>,
    pub(super) has_parent: bool,
    /// The method being compiled; empty in an initializer.
    pub(super) method_name: Vec<u8>,
}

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
        if is_top_level
            && script_state.class_items[class_index as usize]
                .interface_name_items
                .is_empty()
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
        let NewClass::Expr(class_expr) = new_class else {
            return Err(
                self.make_unsupported_error("anonymous classes".to_string(), new_expr.source_span)
            );
        };
        let class_reference = self.compile_class_reference(class_expr)?;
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
        let object_operand = self.compile_chain_object(object_expr, FetchMode::Read)?;
        if *is_nullsafe {
            self.emit_nullsafe_jump(object_operand, false);
        }
        self.check_method_name(method_name)?;
        let method_name = self.compile_member_name(method_name)?;
        let ArgItemList::List(arg_node_items) = arg_items else {
            return Err(self.make_unsupported_error(
                "first-class callables".to_string(),
                call_expr.source_span,
            ));
        };
        let call_line = self.find_line_number(call_expr.source_span);
        self.current_line = call_line;
        self.emit_instruction(Instruction::InitMethodCall {
            object_operand,
            method_name,
        });
        self.compile_argument_items(arg_node_items)?;
        self.current_line = call_line;
        self.emit_instruction(Instruction::DoCall { result_slot });
        Ok(())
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
        let class_reference = self.compile_class_reference(class_expr)?;
        self.check_method_name(method_name)?;
        let method_name = self.compile_member_name(method_name)?;
        let ArgItemList::List(arg_node_items) = arg_items else {
            return Err(self.make_unsupported_error(
                "first-class callables".to_string(),
                call_expr.source_span,
            ));
        };
        let call_line = self.find_line_number(call_expr.source_span);
        self.current_line = call_line;
        self.emit_instruction(Instruction::InitStaticCall {
            class_reference,
            method_name,
        });
        self.compile_argument_items(arg_node_items)?;
        self.current_line = call_line;
        self.emit_instruction(Instruction::DoCall { result_slot });
        Ok(())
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
                let property_name_index = self.read_static_property_name(property_expr)?;
                PathRoot::StaticProperty {
                    class_reference,
                    property_name_index,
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
            ExprKind::Variable(variable_name)
                if fetch_mode != FetchMode::Read && variable_name.get_byte_slice() != b"this" =>
            {
                Ok(Operand::Variable(
                    self.get_variable_slot(variable_name.get_byte_slice()),
                ))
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
            ClassKind::Trait => {
                return Err(self.make_unsupported_error("traits".to_string(), span));
            }
            ClassKind::Enum => {
                return Err(self.make_unsupported_error("enums".to_string(), span));
            }
        };
        let Some(class_name_node) = &class_decl.class_name else {
            return Err(self.make_unsupported_error("anonymous classes".to_string(), span));
        };
        if class_decl.modifier_set.is_readonly {
            return Err(self.make_unsupported_error("readonly classes".to_string(), span));
        }
        let declared_name = class_name_node.name_text.get_byte_slice();
        if matches!(
            declared_name.to_ascii_lowercase().as_slice(),
            b"self" | b"parent" | b"static"
        ) {
            return Err(self.make_fatal_error(
                format!(
                    "Cannot use \"{}\" as a class name as it is reserved",
                    String::from_utf8_lossy(declared_name)
                ),
                class_name_node.source_span,
            ));
        }
        self.check_attribute_items(&class_decl.attribute_items)?;
        let allows_dynamic_properties = class_decl.attribute_items.iter().any(|attribute_node| {
            self.resolve_class_name(&attribute_node.attribute_name)
                .eq_ignore_ascii_case(b"AllowDynamicProperties")
        });
        let class_name = self.qualify_declared_name(declared_name);
        let (parent_name, interface_name_items) = match class_flavor {
            ClassFlavor::Class => (
                class_decl
                    .parent_name_items
                    .first()
                    .map(|name_node| self.resolve_class_name(name_node)),
                &class_decl.interface_name_items,
            ),
            ClassFlavor::Interface => (None, &class_decl.parent_name_items),
        };
        let interface_name_items: Vec<Box<[u8]>> = interface_name_items
            .iter()
            .map(|name_node| self.resolve_class_name(name_node).into())
            .collect();
        let class_context = ClassContext {
            class_name: class_name.clone(),
            has_parent: parent_name.is_some(),
            method_name: Vec::new(),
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
        };
        let class_text = String::from_utf8_lossy(&class_name).into_owned();
        for class_member in &class_decl.member_items {
            match class_member {
                ClassMember::Const {
                    attribute_items,
                    modifier_set,
                    const_type,
                    const_items,
                    source_span,
                } => {
                    if const_type.is_some() {
                        return Err(self.make_unsupported_error(
                            "typed class constants".to_string(),
                            *source_span,
                        ));
                    }
                    if modifier_set.is_static
                        || modifier_set.is_abstract
                        || modifier_set.is_readonly
                    {
                        return Err(self.make_unsupported_error(
                            "this class constant modifier".to_string(),
                            *source_span,
                        ));
                    }
                    self.check_attribute_items(attribute_items)?;
                    for const_item in const_items {
                        let constant_name = const_item.const_name.name_text.get_byte_slice();
                        if constant_name.eq_ignore_ascii_case(b"class") {
                            return Err(self.make_fatal_error(
                                "A class constant must not be called 'class'; it is reserved for class name fetching".to_string(),
                                const_item.const_name.source_span,
                            ));
                        }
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
                                const_item.const_name.source_span,
                            ));
                        }
                        let initializer_index =
                            self.compile_initializer(&class_context, &const_item.value_expr)?;
                        compiled_class.constant_items.push(ClassConstantInfo {
                            constant_name: constant_name.into(),
                            visibility: convert_visibility(modifier_set),
                            is_final: modifier_set.is_final,
                            initializer_index,
                        });
                    }
                }
                ClassMember::Property {
                    attribute_items,
                    modifier_set,
                    property_type,
                    property_items,
                    source_span,
                    ..
                } => {
                    if class_flavor == ClassFlavor::Interface {
                        return Err(self.make_fatal_error(
                            "Interfaces may only include hooked properties".to_string(),
                            *source_span,
                        ));
                    }
                    let unsupported_name = if property_type.is_some() {
                        Some("typed properties")
                    } else if modifier_set.is_readonly {
                        Some("readonly properties")
                    } else if modifier_set.set_visibility.is_some() {
                        Some("asymmetric visibility")
                    } else if modifier_set.is_abstract || modifier_set.is_final {
                        Some("abstract and final properties")
                    } else if property_items
                        .iter()
                        .any(|property_item| !property_item.hook_items.is_empty())
                    {
                        Some("property hooks")
                    } else {
                        None
                    };
                    if let Some(unsupported_name) = unsupported_name {
                        return Err(
                            self.make_unsupported_error(unsupported_name.to_string(), *source_span)
                        );
                    }
                    self.check_attribute_items(attribute_items)?;
                    for property_item in property_items {
                        let property_name = property_item.property_name.name_text.get_byte_slice();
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
                                *source_span,
                            ));
                        }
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
                        });
                    }
                }
                ClassMember::Method(function_decl) => {
                    let method_info =
                        self.compile_method(&class_context, function_decl, class_flavor)?;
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
                ClassMember::TraitUse { source_span, .. } => {
                    return Err(self.make_unsupported_error("traits".to_string(), *source_span));
                }
                ClassMember::EnumCase { source_span, .. } => {
                    return Err(self.make_unsupported_error("enums".to_string(), *source_span));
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

    fn compile_method(
        &mut self,
        class_context: &ClassContext,
        function_decl: &FunctionDecl,
        class_flavor: ClassFlavor,
    ) -> Result<ClassMethodInfo, CompileError> {
        let span = function_decl.source_span;
        let modifier_set = &function_decl.modifier_set;
        let method_name = function_decl.function_name.name_text.get_byte_slice();
        if method_name.eq_ignore_ascii_case(b"__debugInfo") {
            return Err(self.make_unsupported_error("the __debugInfo() method".to_string(), span));
        }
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
        if is_abstract {
            if visibility == MemberVisibility::Private {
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
        Ok(ClassMethodInfo {
            method_name: method_name.into(),
            function_index,
            visibility,
            is_static: modifier_set.is_static,
            is_abstract,
            is_final: modifier_set.is_final,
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
    fn check_constant_expression(&self, value_expr: &ExprNode) -> Result<(), CompileError> {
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
            ExprKind::New { .. } => Err(self.make_fatal_error(
                "New expressions are not supported in this context".to_string(),
                value_expr.source_span,
            )),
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
            ExprKind::ArrayDim {
                array_expr,
                index_expr,
            } => {
                let Some(index_expr) = index_expr else {
                    return Err(
                        self.make_fatal_error("Cannot use [] for reading".to_string(), span)
                    );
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
                // runs (an included file runs in the includer's scope).
                None if self.is_main_function => {}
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
    fn resolve_class_name(&self, name_node: &NameNode) -> Vec<u8> {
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
