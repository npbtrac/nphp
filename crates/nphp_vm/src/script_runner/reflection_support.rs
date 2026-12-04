//! What the engine tells extensions about declared code
//! (`EngineInspector::describe_*`), and the actions reflection needs
//! (reading members as their class would, evaluating a parameter's
//! default): php-src's reflection reads `zend_class_entry` and
//! `zend_function` directly; nphp's extensions get descriptions.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use nphp_compiler::bytecode::{
    AttributeInfo, ClassFlavor, ClassTypeItem, CompiledClass, CompiledScript, MemberVisibility,
    TypeDecl,
};
use nphp_ext_api::{
    AttributeDescription, AttributeSource, ClassDescription, ClassKind, ConstantDescription,
    ExtensionDescription, FunctionDescription, FunctionTarget, GlobalConstantDescription,
    MemberAccess, ParameterDescription, PropertyDescription, SourceLocation, TypeDescription,
    TypePart,
};
use nphp_runtime::{ArrayKey, ObjectHandle, PhpArray, PhpString, PhpValue};

use super::class_registry::{MethodBody, RuntimeClass, RuntimeMethod, get_display_class_name};
use super::closure_operation::{downcast_closure, read_closure_data};
use super::{
    CallFrame, CallTarget, FunctionHandle, MethodContext, PendingCall, RaisedError, ScriptRunner,
};
use crate::builtin_registry::BuiltinFunction;
use crate::value_operation::ThrownError;

/// `Attribute::TARGET_*`.
const ATTRIBUTE_TARGET_CLASS: i64 = 1;
const ATTRIBUTE_TARGET_FUNCTION: i64 = 2;
const ATTRIBUTE_TARGET_METHOD: i64 = 4;
const ATTRIBUTE_TARGET_PROPERTY: i64 = 8;
const ATTRIBUTE_TARGET_CLASS_CONSTANT: i64 = 16;
const ATTRIBUTE_TARGET_PARAMETER: i64 = 32;

/// The extension that engine classes and functions belong to.
pub(super) const CORE_EXTENSION_NAME: &str = "Core";

impl ScriptRunner<'_> {
    /// `ClassDescription` of a declared class.
    pub(super) fn describe_runtime_class(
        &self,
        runtime_class: &Rc<RuntimeClass>,
    ) -> ClassDescription {
        let compiled_class = self.find_compiled_class(runtime_class);
        let is_internal = self.is_internal_class(runtime_class);
        let source_location = match (&compiled_class, is_internal) {
            (Some((_, compiled_class)), false) => SourceLocation {
                file_path: Some(runtime_class.declared_path.to_string()),
                start_line: runtime_class.declared_line,
                end_line: compiled_class.end_line,
                doc_comment: compiled_class
                    .doc_comment
                    .as_ref()
                    .map(|comment_bytes| PhpString::from(&comment_bytes[..])),
            },
            _ => SourceLocation::default(),
        };
        let has_abstract_method = runtime_class.class_flavor == ClassFlavor::Class
            && runtime_class
                .method_map
                .values()
                .any(|runtime_method| runtime_method.is_abstract);
        let is_cloneable = runtime_class.class_flavor == ClassFlavor::Class
            && !runtime_class.is_abstract
            && runtime_class
                .magic_method_set
                .clone_method
                .as_ref()
                .is_none_or(|clone_method| clone_method.visibility == MemberVisibility::Public)
            && !matches!(
                runtime_class.lower_name.as_slice(),
                b"generator" | b"fiber" | b"weakreference"
            );
        ClassDescription {
            class_name: runtime_class.class_name.clone(),
            class_kind: match runtime_class.class_flavor {
                ClassFlavor::Class => ClassKind::PlainClass,
                ClassFlavor::Interface => ClassKind::InterfaceKind,
                ClassFlavor::Trait => ClassKind::TraitKind,
                ClassFlavor::Enum => ClassKind::EnumKind,
            },
            is_explicit_abstract: runtime_class.is_abstract,
            has_abstract_method,
            is_final: runtime_class.is_final || runtime_class.class_flavor == ClassFlavor::Enum,
            is_readonly: runtime_class.is_readonly,
            is_anonymous: runtime_class.class_name.get_byte_slice().contains(&0),
            is_internal,
            extension_name: is_internal
                .then(|| self.find_extension_name(runtime_class.source_key.0))
                .flatten(),
            parent_name: runtime_class
                .parent_class
                .as_ref()
                .map(|parent_class| parent_class.class_name.clone()),
            interface_name_items: runtime_class.interface_name_items.clone(),
            trait_name_items: runtime_class.trait_name_items.clone(),
            source_location,
            constructor_name: runtime_class
                .magic_method_set
                .constructor_method
                .as_ref()
                .map(|constructor_method| constructor_method.method_name.clone()),
            method_name_items: self
                .collect_method_order(runtime_class)
                .into_iter()
                .filter_map(|lower_name| {
                    runtime_class
                        .method_map
                        .get(&lower_name)
                        // An abstract property hook isn't a method.
                        .filter(|runtime_method| runtime_method.hooked_property_name.is_none())
                        .map(|runtime_method| runtime_method.method_name.clone())
                })
                .collect(),
            property_name_items: self.collect_property_order(runtime_class),
            constant_name_items: self.collect_constant_order(runtime_class),
            is_cloneable,
            attribute_items: match &compiled_class {
                Some((compiled_script, compiled_class)) => self.describe_attribute_items(
                    &compiled_class.attribute_items,
                    compiled_script,
                    &runtime_class.declared_path,
                    Some(runtime_class.clone()),
                    ATTRIBUTE_TARGET_CLASS,
                ),
                None => Vec::new(),
            },
            enum_backing_type: runtime_class
                .enum_backing
                .map(|enum_backing| match enum_backing {
                    nphp_compiler::bytecode::EnumBacking::Int => "int",
                    nphp_compiler::bytecode::EnumBacking::String => "string",
                }),
            enum_case_items: runtime_class
                .enum_case_items
                .iter()
                .map(|case_name| PhpString::from(&case_name[..]))
                .collect(),
            trait_alias_items: self.collect_trait_aliases(runtime_class),
        }
    }

    /// `use T { m as alias; }` rules of a class, as `alias =>
    /// Trait::method`; an alias without a trait name gets the first trait
    /// of its `use` that has the method.
    fn collect_trait_aliases(&self, runtime_class: &RuntimeClass) -> Vec<(PhpString, PhpString)> {
        let Some((_, compiled_class)) = self.find_compiled_class(runtime_class) else {
            return Vec::new();
        };
        let mut alias_items = Vec::new();
        for trait_use in &compiled_class.trait_use_items {
            for trait_rule in &trait_use.rule_items {
                let nphp_compiler::bytecode::TraitRule::Alias {
                    trait_name,
                    method_name,
                    alias_name: Some(alias_name),
                    ..
                } = trait_rule
                else {
                    continue;
                };
                let lower_method = method_name.to_ascii_lowercase();
                let trait_class = match trait_name {
                    Some(trait_name) => self.find_class(trait_name),
                    None => trait_use.trait_name_items.iter().find_map(|trait_name| {
                        self.find_class(trait_name).filter(|trait_class| {
                            trait_class.method_map.contains_key(&lower_method)
                        })
                    }),
                };
                let Some(trait_class) = trait_class else {
                    continue;
                };
                let mut target_text = trait_class.class_name.get_byte_slice().to_vec();
                target_text.extend_from_slice(b"::");
                target_text.extend_from_slice(method_name);
                alias_items.push((
                    PhpString::from(&alias_name[..]),
                    PhpString::from(&target_text[..]),
                ));
            }
        }
        alias_items
    }

    /// php-src's function table order: the class's own methods in
    /// declaration order, then the ones its traits added, then the
    /// inherited ones (the parent's order), then the rest.
    fn collect_method_order(&self, runtime_class: &Rc<RuntimeClass>) -> Vec<Vec<u8>> {
        let is_own_method = |lower_name: &Vec<u8>| {
            runtime_class
                .method_map
                .get(lower_name)
                .is_some_and(|runtime_method| {
                    runtime_method.declaring_class_id == runtime_class.class_id
                })
        };
        let mut lower_name_items: Vec<Vec<u8>> = Vec::new();
        let mut seen_name_set: HashSet<Vec<u8>> = HashSet::new();
        if let Some((_, compiled_class)) = self.find_compiled_class(runtime_class) {
            for method_info in &compiled_class.method_items {
                let lower_name = method_info.method_name.to_ascii_lowercase();
                if is_own_method(&lower_name) && seen_name_set.insert(lower_name.clone()) {
                    lower_name_items.push(lower_name);
                }
            }
        }
        for lower_name in &runtime_class.method_order_items {
            if is_own_method(lower_name) && seen_name_set.insert(lower_name.clone()) {
                lower_name_items.push(lower_name.clone());
            }
        }
        if let Some(parent_class) = &runtime_class.parent_class {
            for lower_name in self.collect_method_order(parent_class) {
                if runtime_class.method_map.contains_key(&lower_name)
                    && seen_name_set.insert(lower_name.clone())
                {
                    lower_name_items.push(lower_name);
                }
            }
        }
        for lower_name in &runtime_class.method_order_items {
            if runtime_class.method_map.contains_key(lower_name)
                && seen_name_set.insert(lower_name.clone())
            {
                lower_name_items.push(lower_name.clone());
            }
        }
        lower_name_items
    }

    /// php-src's `common.prototype`: the parent's method (or its own
    /// prototype) that a method overrides, else the interface method it
    /// implements. A constructor has one only from an interface or an
    /// abstract parent constructor.
    fn find_method_prototype(
        &self,
        declaring_class: &Rc<RuntimeClass>,
        lower_name: &[u8],
    ) -> Option<PhpString> {
        let is_constructor = lower_name == b"__construct";
        if let Some(parent_class) = &declaring_class.parent_class
            && let Some(parent_method) = parent_class.method_map.get(lower_name)
            && parent_method.visibility != MemberVisibility::Private
            && let Some(parent_declaring) = self
                .class_items
                .get(parent_method.declaring_class_id as usize)
        {
            let parent_prototype = self.find_method_prototype(parent_declaring, lower_name);
            if !is_constructor || parent_method.is_abstract || parent_prototype.is_some() {
                return Some(
                    parent_prototype.unwrap_or_else(|| parent_declaring.class_name.clone()),
                );
            }
            return None;
        }
        for interface_name in &declaring_class.interface_name_items {
            if let Some(interface_class) = self.find_class(interface_name.get_byte_slice())
                && let Some(interface_method) = interface_class.method_map.get(lower_name)
                && let Some(interface_declaring) = self
                    .class_items
                    .get(interface_method.declaring_class_id as usize)
            {
                return Some(interface_declaring.class_name.clone());
            }
        }
        None
    }

    /// A built-in class: the engine's (no unit) or an extension's stub.
    pub(super) fn is_internal_class(&self, runtime_class: &RuntimeClass) -> bool {
        runtime_class.source_key.0 == 0
            || self
                .extension_registry
                .stub_module_map
                .contains_key(&runtime_class.source_key.0)
    }

    /// The extension of a stub, by its unit's address; Core for the
    /// engine's own declarations.
    fn find_extension_name(&self, unit_address: usize) -> Option<String> {
        if unit_address == 0 {
            return Some(CORE_EXTENSION_NAME.to_string());
        }
        self.extension_registry
            .stub_module_map
            .get(&unit_address)
            .map(|extension_module| extension_module.extension_name.to_string())
    }

    /// The compiled declaration a class was linked from.
    fn find_compiled_class<'unit>(
        &'unit self,
        runtime_class: &RuntimeClass,
    ) -> Option<(Arc<CompiledScript>, &'unit CompiledClass)> {
        let (unit_address, class_index) = runtime_class.source_key;
        let compiled_script = self
            .loaded_unit_items
            .iter()
            .find(|compiled_script| Arc::as_ptr(compiled_script) as usize == unit_address)?;
        let compiled_class = compiled_script.class_items.get(class_index as usize)?;
        Some((compiled_script.clone(), compiled_class))
    }

    /// Properties in php-src's order: the class's own (static ones too)
    /// in declaration order, then its parent's, without the parent's
    /// private ones.
    fn collect_property_order(&self, runtime_class: &Rc<RuntimeClass>) -> Vec<PhpString> {
        let mut own_items: Vec<(usize, PhpString)> = runtime_class
            .property_map
            .values()
            .filter(|runtime_property| {
                runtime_property.declaring_class_id == runtime_class.class_id
            })
            .map(|runtime_property| {
                (
                    runtime_property.declaration_index,
                    runtime_property.property_name.clone(),
                )
            })
            .collect();
        own_items.extend(
            runtime_class
                .static_property_map
                .iter()
                .filter(|(_, static_property)| {
                    static_property.declaring_class_id == runtime_class.class_id
                })
                .map(|(property_name, static_property)| {
                    (
                        static_property.declaration_index,
                        PhpString::from(&property_name[..]),
                    )
                }),
        );
        own_items.sort_by_key(|(declaration_index, _)| *declaration_index);
        let mut name_items: Vec<PhpString> = own_items.into_iter().map(|(_, name)| name).collect();
        if let Some(parent_class) = &runtime_class.parent_class {
            for property_name in self.collect_property_order(parent_class) {
                if name_items.contains(&property_name) {
                    continue;
                }
                let property_bytes = property_name.get_byte_slice();
                let is_private = match runtime_class.property_map.get(property_bytes) {
                    Some(runtime_property) => {
                        runtime_property.visibility == MemberVisibility::Private
                    }
                    None => runtime_class
                        .static_property_map
                        .get(property_bytes)
                        .is_none_or(|static_property| {
                            static_property.visibility == MemberVisibility::Private
                        }),
                };
                if !is_private {
                    name_items.push(property_name);
                }
            }
        }
        name_items
    }

    /// Constants in php-src's order: the class's own in declaration
    /// order, then its parent's, then its interfaces'.
    fn collect_constant_order(&self, runtime_class: &Rc<RuntimeClass>) -> Vec<PhpString> {
        let mut name_items: Vec<PhpString> = Vec::new();
        let push_name = |name_items: &mut Vec<PhpString>, constant_name: &[u8]| {
            if runtime_class.constant_map.contains_key(constant_name)
                && !name_items
                    .iter()
                    .any(|known_name| known_name.get_byte_slice() == constant_name)
            {
                name_items.push(PhpString::from(constant_name));
            }
        };
        if let Some((_, compiled_class)) = self.find_compiled_class(runtime_class) {
            for constant_info in &compiled_class.constant_items {
                push_name(&mut name_items, &constant_info.constant_name);
            }
        }
        // Constants that came from traits.
        let mut trait_name_items: Vec<&[u8]> = runtime_class
            .constant_map
            .iter()
            .filter(|(_, runtime_constant)| {
                runtime_constant.declaring_class_id == runtime_class.class_id
            })
            .map(|(constant_name, _)| constant_name.as_slice())
            .collect();
        trait_name_items.sort_unstable();
        for constant_name in trait_name_items {
            push_name(&mut name_items, constant_name);
        }
        if let Some(parent_class) = &runtime_class.parent_class {
            for constant_name in self.collect_constant_order(parent_class) {
                push_name(&mut name_items, constant_name.get_byte_slice());
            }
        }
        for interface_name in &runtime_class.interface_name_items {
            if let Some(interface_class) = self.find_class(interface_name.get_byte_slice()) {
                for constant_name in self.collect_constant_order(&interface_class) {
                    push_name(&mut name_items, constant_name.get_byte_slice());
                }
            }
        }
        let mut other_name_items: Vec<&Vec<u8>> = runtime_class.constant_map.keys().collect();
        other_name_items.sort_unstable();
        for constant_name in other_name_items {
            push_name(&mut name_items, constant_name);
        }
        name_items
    }

    /// The function, method or closure a target names, as a handle (or a
    /// built-in) with what describing it needs.
    fn resolve_function_target(&self, function_target: &FunctionTarget) -> Option<ResolvedTarget> {
        match function_target {
            FunctionTarget::NamedFunction(function_name) => {
                let name_bytes = function_name.get_byte_slice();
                let name_bytes = name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes);
                match self.find_call_target(name_bytes)? {
                    CallTarget::User(function_handle) => Some(ResolvedTarget {
                        call_target: CallTarget::User(function_handle),
                        runtime_method: None,
                        method_class: None,
                        closure_label: None,
                    }),
                    CallTarget::Builtin(builtin_function) => Some(ResolvedTarget {
                        call_target: CallTarget::Builtin(builtin_function),
                        runtime_method: None,
                        method_class: None,
                        closure_label: None,
                    }),
                    _ => None,
                }
            }
            FunctionTarget::ClassMethod {
                class_name,
                method_name,
            } => {
                let runtime_class = self.find_class(class_name.get_byte_slice())?;
                let runtime_method = runtime_class
                    .method_map
                    .get(&method_name.get_byte_slice().to_ascii_lowercase())?
                    .clone();
                Some(ResolvedTarget {
                    call_target: runtime_method.get_call_target(),
                    runtime_method: Some(runtime_method),
                    method_class: Some(runtime_class),
                    closure_label: None,
                })
            }
            FunctionTarget::PropertyHook {
                class_name,
                property_name,
                is_set_hook,
            } => {
                let runtime_class = self.find_class(class_name.get_byte_slice())?;
                let runtime_property = runtime_class
                    .property_map
                    .get(property_name.get_byte_slice())?;
                let runtime_method = if *is_set_hook {
                    runtime_property.set_hook.clone()?
                } else {
                    runtime_property.get_hook.clone()?
                };
                Some(ResolvedTarget {
                    call_target: runtime_method.get_call_target(),
                    runtime_method: Some(runtime_method),
                    method_class: Some(runtime_class),
                    closure_label: None,
                })
            }
            FunctionTarget::ClosureObject(closure_object) => {
                let native_payload = read_closure_data(closure_object)?;
                let closure_data = downcast_closure(&native_payload);
                Some(ResolvedTarget {
                    call_target: closure_data.call_target.clone(),
                    runtime_method: None,
                    method_class: closure_data.scope_class.clone(),
                    closure_label: (!closure_data.is_from_callable)
                        .then(|| PhpString::from(&*closure_data.function_label)),
                })
            }
        }
    }

    /// `FunctionDescription` of a function, method or closure.
    pub(super) fn describe_function_target(
        &self,
        function_target: &FunctionTarget,
    ) -> Option<FunctionDescription> {
        let resolved_target = self.resolve_function_target(function_target)?;
        let closure_static = match function_target {
            FunctionTarget::ClosureObject(closure_object) => Some(
                read_closure_data(closure_object)
                    .is_some_and(|native_payload| downcast_closure(&native_payload).is_static),
            ),
            _ => None,
        };
        let builtin_name = match function_target {
            FunctionTarget::NamedFunction(function_name) => Some(function_name.clone()),
            _ => None,
        };
        self.describe_resolved_target(&resolved_target, closure_static, builtin_name)
    }

    /// `FunctionDescription` of a resolved target; `closure_static` is set
    /// for a closure (whether it is `static`).
    fn describe_resolved_target(
        &self,
        resolved_target: &ResolvedTarget,
        closure_static: Option<bool>,
        builtin_name: Option<PhpString>,
    ) -> Option<FunctionDescription> {
        let runtime_method = resolved_target.runtime_method.as_deref();
        let (method_access, is_static, is_abstract, is_final, declaring_class_name) =
            match runtime_method {
                Some(runtime_method) => (
                    convert_member_access(runtime_method.visibility),
                    runtime_method.is_static,
                    runtime_method.is_abstract,
                    runtime_method.is_final,
                    Some(runtime_method.declaring_class_name.clone()),
                ),
                None => (MemberAccess::PublicAccess, false, false, false, None),
            };
        let prototype_class_name = runtime_method.and_then(|runtime_method| {
            let declaring_class = self
                .class_items
                .get(runtime_method.declaring_class_id as usize)?;
            self.find_method_prototype(
                declaring_class,
                &runtime_method
                    .method_name
                    .get_byte_slice()
                    .to_ascii_lowercase(),
            )
        });
        let is_static = closure_static.unwrap_or(is_static);
        // php-src resolves `self` and `parent` in a class's method types
        // when the class is known while compiling (not in a trait).
        let type_class = runtime_method
            .and_then(|runtime_method| {
                self.class_items
                    .get(runtime_method.declaring_class_id as usize)
            })
            .filter(|declaring_class| {
                declaring_class.class_flavor != ClassFlavor::Trait
                    && !declaring_class.class_name.get_byte_slice().contains(&0)
            })
            .cloned();
        let describe_method_type =
            |type_decl: &TypeDecl| describe_scoped_type(type_decl, type_class.as_ref());
        let mut function_description = FunctionDescription {
            function_name: PhpString::create_empty(),
            declaring_class_name,
            method_access,
            is_static,
            is_abstract,
            is_final,
            is_internal: true,
            // Any `Closure` (`strlen(...)` too, as php-src's fake
            // closures).
            is_closure: closure_static.is_some(),
            is_generator: false,
            returns_reference: false,
            is_deprecated: false,
            extension_name: Some(CORE_EXTENSION_NAME.to_string()),
            source_location: SourceLocation::default(),
            parameter_items: Vec::new(),
            return_type: None,
            tentative_return_type: None,
            prototype_class_name,
            attribute_items: Vec::new(),
        };
        // A method's (or a closure's) attributes run in its class scope.
        let attribute_scope = match runtime_method {
            Some(runtime_method) => self
                .class_items
                .get(runtime_method.declaring_class_id as usize)
                .cloned(),
            None => resolved_target.method_class.clone(),
        };
        match &resolved_target.call_target {
            CallTarget::User(function_handle) => {
                let compiled_function = function_handle.get_function();
                function_description.attribute_items = self.describe_attribute_items(
                    &compiled_function.attribute_items,
                    &function_handle.compiled_script,
                    &function_handle.unit_path,
                    attribute_scope.clone(),
                    if runtime_method.is_some() {
                        ATTRIBUTE_TARGET_METHOD
                    } else {
                        ATTRIBUTE_TARGET_FUNCTION
                    },
                );
                function_description.function_name =
                    match (&resolved_target.closure_label, runtime_method) {
                        (Some(closure_label), _) => closure_label.clone(),
                        (None, Some(runtime_method)) => runtime_method.method_name.clone(),
                        (None, None) => PhpString::from(&compiled_function.function_name[..]),
                    };
                function_description.is_internal = compiled_function.is_internal;
                function_description.is_generator = compiled_function.is_generator;
                function_description.returns_reference = compiled_function.returns_reference;
                function_description.is_deprecated = compiled_function.deprecation_note.is_some();
                function_description.extension_name = if compiled_function.is_internal {
                    self.find_extension_name(Arc::as_ptr(&function_handle.compiled_script) as usize)
                } else {
                    None
                };
                if !compiled_function.is_internal {
                    function_description.source_location = SourceLocation {
                        file_path: Some(function_handle.unit_path.to_string()),
                        start_line: compiled_function.declared_line,
                        end_line: compiled_function
                            .end_line
                            .max(compiled_function.declared_line),
                        doc_comment: compiled_function
                            .doc_comment
                            .as_ref()
                            .map(|comment_bytes| PhpString::from(&comment_bytes[..])),
                    };
                }
                function_description.parameter_items = compiled_function
                    .parameter_items
                    .iter()
                    .map(|parameter_info| ParameterDescription {
                        parameter_name: PhpString::from(&parameter_info.parameter_name[..]),
                        parameter_type: parameter_info
                            .parameter_type
                            .as_ref()
                            .map(describe_method_type),
                        is_by_reference: parameter_info.is_by_reference,
                        is_prefer_reference: parameter_info.is_prefer_reference,
                        is_variadic: parameter_info.is_variadic,
                        is_optional: parameter_info.is_optional,
                        // A default before a required parameter is dropped.
                        has_default_value: parameter_info.default_initializer_index.is_some()
                            && parameter_info.is_optional,
                        default_constant_name: parameter_info
                            .default_constant_name
                            .as_ref()
                            .map(|constant_name| PhpString::from(&constant_name[..])),
                        default_export_text: parameter_info
                            .default_export_text
                            .as_deref()
                            .map(PhpString::from),
                        is_promoted: parameter_info.is_promoted,
                        attribute_items: self.describe_attribute_items(
                            &parameter_info.attribute_items,
                            &function_handle.compiled_script,
                            &function_handle.unit_path,
                            attribute_scope.clone(),
                            ATTRIBUTE_TARGET_PARAMETER,
                        ),
                    })
                    .collect();
                let return_type = compiled_function
                    .return_type
                    .as_ref()
                    .map(describe_method_type);
                if compiled_function.has_tentative_return_type {
                    function_description.tentative_return_type = return_type;
                } else {
                    function_description.return_type = return_type;
                }
            }
            CallTarget::Builtin(_) => {
                function_description.function_name = match (runtime_method, builtin_name) {
                    (Some(runtime_method), _) => runtime_method.method_name.clone(),
                    (None, Some(function_name)) => function_name,
                    (None, None) => PhpString::from("{closure}"),
                };
            }
            _ => return None,
        }
        Some(function_description)
    }

    /// `PropertyDescription` of a declared property.
    pub(super) fn describe_class_property(
        &self,
        runtime_class: &Rc<RuntimeClass>,
        property_name: &[u8],
    ) -> Option<PropertyDescription> {
        if let Some(runtime_property) = runtime_class.property_map.get(property_name) {
            // A parent's private property isn't the class's.
            if runtime_property.visibility == MemberVisibility::Private
                && runtime_property.declaring_class_id != runtime_class.class_id
            {
                return None;
            }
            let declaring_class = self
                .class_items
                .get(runtime_property.declaring_class_id as usize)?;
            let property_source = self.find_property_info(declaring_class, property_name);
            let property_info = property_source
                .as_ref()
                .map(|(_, property_info)| property_info.clone());
            let is_promoted = property_info
                .as_ref()
                .is_some_and(|property_info| property_info.is_promoted);
            let has_initializer = runtime_property.initializer_handle.is_some();
            let type_class = (declaring_class.class_flavor != ClassFlavor::Trait
                && !declaring_class.class_name.get_byte_slice().contains(&0))
            .then_some(declaring_class);
            let property_type = runtime_property
                .property_type
                .as_ref()
                .map(|type_decl| describe_scoped_type(type_decl, type_class));
            let settable_type = match &runtime_property.set_hook {
                Some(set_hook) => match &set_hook.method_body {
                    // `set => ...` takes the property's type.
                    MethodBody::Compiled(function_handle) => match function_handle
                        .get_function()
                        .parameter_items
                        .first()
                        .and_then(|parameter_info| parameter_info.parameter_type.as_ref())
                    {
                        Some(type_decl) => Some(describe_scoped_type(type_decl, type_class)),
                        None => property_type.clone(),
                    },
                    MethodBody::Builtin(_) => property_type.clone(),
                },
                None if runtime_property.is_virtual => Some(TypeDescription {
                    type_text: "never".to_string(),
                    allows_null: false,
                    part_items: vec![TypePart::BuiltinPart("never")],
                }),
                None => property_type.clone(),
            };
            return Some(PropertyDescription {
                property_name: runtime_property.property_name.clone(),
                declaring_class_name: runtime_property.declaring_class_name.clone(),
                property_access: convert_member_access(runtime_property.visibility),
                set_access: runtime_property.set_visibility.map(convert_member_access),
                is_static: false,
                is_readonly: runtime_property.is_readonly,
                is_abstract: runtime_property.is_abstract,
                // `private(set)` makes a property final (PHP 8.4).
                is_final: runtime_property.is_final
                    || runtime_property.set_visibility == Some(MemberVisibility::Private),
                is_virtual: runtime_property.is_virtual,
                is_promoted,
                property_type,
                has_default_value: !is_promoted
                    && !runtime_property.is_virtual
                    && (has_initializer || runtime_property.property_type.is_none()),
                has_get_hook: runtime_property.get_hook.is_some(),
                has_set_hook: runtime_property.set_hook.is_some(),
                settable_type,
                attribute_items: match &property_source {
                    Some((holding_class, property_info)) => self.describe_member_attributes(
                        holding_class,
                        &property_info.attribute_items,
                        ATTRIBUTE_TARGET_PROPERTY,
                    ),
                    None => Vec::new(),
                },
                doc_comment: property_info
                    .and_then(|property_info| property_info.doc_comment)
                    .map(|comment_bytes| PhpString::from(&comment_bytes[..])),
            });
        }
        let static_property = runtime_class.static_property_map.get(property_name)?;
        if static_property.visibility == MemberVisibility::Private
            && static_property.declaring_class_id != runtime_class.class_id
        {
            return None;
        }
        let declaring_class = self
            .class_items
            .get(static_property.declaring_class_id as usize)?;
        let property_info =
            self.find_compiled_class(declaring_class)
                .and_then(|(_, compiled_class)| {
                    compiled_class
                        .property_items
                        .iter()
                        .find(|property_info| &property_info.property_name[..] == property_name)
                        .cloned()
                });
        Some(PropertyDescription {
            property_name: PhpString::from(property_name),
            declaring_class_name: static_property.declaring_class_name.clone(),
            property_access: convert_member_access(static_property.visibility),
            set_access: None,
            is_static: true,
            is_readonly: false,
            is_abstract: false,
            is_final: property_info
                .as_ref()
                .is_some_and(|property_info| property_info.is_final),
            is_virtual: false,
            is_promoted: false,
            property_type: static_property
                .property_type
                .as_ref()
                .map(|type_decl| describe_scoped_type(type_decl, Some(declaring_class))),
            has_default_value: static_property.initializer_handle.is_some()
                || static_property.property_type.is_none(),
            has_get_hook: false,
            has_set_hook: false,
            settable_type: static_property
                .property_type
                .as_ref()
                .map(|type_decl| describe_scoped_type(type_decl, Some(declaring_class))),
            attribute_items: self.describe_member_attributes(
                declaring_class,
                property_info
                    .as_ref()
                    .map(|property_info| property_info.attribute_items.as_slice())
                    .unwrap_or_default(),
                ATTRIBUTE_TARGET_PROPERTY,
            ),
            doc_comment: property_info
                .and_then(|property_info| property_info.doc_comment)
                .map(|comment_bytes| PhpString::from(&comment_bytes[..])),
        })
    }

    /// `ConstantDescription` of a class constant or enum case.
    pub(super) fn describe_class_constant(
        &self,
        runtime_class: &Rc<RuntimeClass>,
        constant_name: &[u8],
    ) -> Option<ConstantDescription> {
        let runtime_constant = runtime_class.constant_map.get(constant_name)?;
        let owner_class = self
            .class_items
            .get(runtime_constant.declaring_class_id as usize)?;
        let constant_attribute_items = self
            .find_compiled_class(owner_class)
            .and_then(|(_, compiled_class)| {
                compiled_class
                    .constant_items
                    .iter()
                    .find(|constant_info| &constant_info.constant_name[..] == constant_name)
                    .map(|constant_info| constant_info.attribute_items.clone())
            })
            .unwrap_or_default();
        let attribute_items = self.describe_member_attributes(
            owner_class,
            &constant_attribute_items,
            ATTRIBUTE_TARGET_CLASS_CONSTANT,
        );
        let declaring_class = Some(owner_class)
            .filter(|declaring_class| declaring_class.class_flavor != ClassFlavor::Trait);
        Some(ConstantDescription {
            constant_name: runtime_constant.constant_name.clone(),
            declaring_class_name: runtime_constant.declaring_class_name.clone(),
            constant_access: convert_member_access(runtime_constant.visibility),
            is_final: runtime_constant.is_final,
            is_enum_case: runtime_constant.is_enum_case,
            is_deprecated: runtime_constant.deprecation_note.is_some(),
            constant_type: runtime_constant
                .constant_type
                .as_ref()
                .map(|type_decl| describe_scoped_type(type_decl, declaring_class)),
            attribute_items,
        })
    }

    /// The compiled declaration of a property, in its class or (for one a
    /// trait added) in one of the class's traits, with the class that
    /// holds it.
    fn find_property_info(
        &self,
        declaring_class: &Rc<RuntimeClass>,
        property_name: &[u8],
    ) -> Option<(Rc<RuntimeClass>, nphp_compiler::bytecode::ClassPropertyInfo)> {
        let found_info =
            self.find_compiled_class(declaring_class)
                .and_then(|(_, compiled_class)| {
                    compiled_class
                        .property_items
                        .iter()
                        .find(|property_info| &property_info.property_name[..] == property_name)
                        .cloned()
                });
        if let Some(property_info) = found_info {
            return Some((declaring_class.clone(), property_info));
        }
        declaring_class
            .trait_name_items
            .iter()
            .find_map(|trait_name| {
                let trait_class = self.find_class(trait_name.get_byte_slice())?;
                self.find_property_info(&trait_class, property_name)
            })
    }

    /// The attributes of a member (property, constant) declared in a class.
    fn describe_member_attributes(
        &self,
        declaring_class: &Rc<RuntimeClass>,
        attribute_items: &[AttributeInfo],
        attribute_target: i64,
    ) -> Vec<AttributeDescription> {
        match self.find_compiled_class(declaring_class) {
            Some((compiled_script, _)) => self.describe_attribute_items(
                attribute_items,
                &compiled_script,
                &declaring_class.declared_path,
                Some(declaring_class.clone()),
                attribute_target,
            ),
            None => Vec::new(),
        }
    }

    /// `AttributeDescription`s of a declaration's attributes, with what
    /// computes their arguments.
    fn describe_attribute_items(
        &self,
        attribute_items: &[AttributeInfo],
        compiled_script: &Arc<CompiledScript>,
        unit_path: &Rc<str>,
        scope_class: Option<Rc<RuntimeClass>>,
        attribute_target: i64,
    ) -> Vec<AttributeDescription> {
        attribute_items
            .iter()
            .map(|attribute_info| AttributeDescription {
                attribute_name: PhpString::from(&attribute_info.attribute_name[..]),
                argument_name_items: attribute_info
                    .argument_name_items
                    .iter()
                    .map(|argument_name| {
                        argument_name
                            .as_ref()
                            .map(|argument_name| PhpString::from(&argument_name[..]))
                    })
                    .collect(),
                attribute_target,
                is_repeated: attribute_items
                    .iter()
                    .filter(|other_info| {
                        other_info
                            .attribute_name
                            .eq_ignore_ascii_case(&attribute_info.attribute_name)
                    })
                    .count()
                    > 1,
                line_number: attribute_info.line_number,
                argument_source: AttributeSource(Rc::new(AttributeArguments {
                    arguments_handle: attribute_info.arguments_index.map(|arguments_index| {
                        FunctionHandle {
                            compiled_script: compiled_script.clone(),
                            function_index: Some(arguments_index),
                            unit_path: unit_path.clone(),
                        }
                    }),
                    scope_class: scope_class.clone(),
                    unit_handle: FunctionHandle {
                        compiled_script: compiled_script.clone(),
                        function_index: None,
                        unit_path: unit_path.clone(),
                    },
                })),
            })
            .collect()
    }

    /// An attribute's arguments: positional ones by position, named ones
    /// by name.
    pub(super) fn evaluate_attribute_arguments(
        &mut self,
        current_frame: &mut CallFrame,
        attribute_description: &AttributeDescription,
        line_number: u32,
    ) -> Result<PhpArray, RaisedError> {
        let mut argument_items = PhpArray::create_empty();
        let Some(attribute_arguments) = attribute_description
            .argument_source
            .0
            .downcast_ref::<AttributeArguments>()
        else {
            return Ok(argument_items);
        };
        let Some(arguments_handle) = attribute_arguments.arguments_handle.clone() else {
            return Ok(argument_items);
        };
        let pending_call = PendingCall {
            call_target: CallTarget::User(arguments_handle),
            display_name: Vec::new(),
            positional_items: Vec::new(),
            named_items: Vec::new(),
            method_context: attribute_arguments.scope_class.clone().map(|scope_class| {
                MethodContext {
                    this_object: None,
                    static_scope_id: scope_class.class_id,
                    scope_class: scope_class.clone(),
                    static_class: scope_class,
                    hook_property_name: None,
                }
            }),
            magic_name: None,
            captured_items: Vec::new(),
            function_label: None,
        };
        let PhpValue::Array(value_items) =
            self.run_nested_call(Some(current_frame), pending_call, line_number)?
        else {
            return Ok(argument_items);
        };
        for ((_, argument_value), argument_name) in value_items
            .iterate_entry_items()
            .zip(attribute_description.argument_name_items.iter())
        {
            let argument_value = argument_value.clone();
            match argument_name {
                Some(argument_name) => argument_items
                    .set_value(ArrayKey::String(argument_name.clone()), argument_value),
                None => {
                    let _ = argument_items.push_value(argument_value);
                }
            }
        }
        Ok(argument_items)
    }

    /// Calls a target as if from where an attribute is written (its file,
    /// line and `strict_types`).
    pub(super) fn call_from_attribute(
        &mut self,
        current_frame: &mut CallFrame,
        attribute_description: &AttributeDescription,
        function_target: &FunctionTarget,
        this_object: Option<ObjectHandle>,
        argument_array: &PhpArray,
    ) -> Result<PhpValue, RaisedError> {
        let Some(attribute_arguments) = attribute_description
            .argument_source
            .0
            .downcast_ref::<AttributeArguments>()
        else {
            return self.call_resolved_target(
                current_frame,
                function_target,
                this_object,
                argument_array,
                current_frame.call_line,
            );
        };
        let unit_handle = attribute_arguments.unit_handle.clone();
        let saved_active_path = self.active_unit_path.clone();
        self.active_unit_path = unit_handle.unit_path.clone();
        let saved_handle = std::mem::replace(&mut current_frame.function_handle, unit_handle);
        let call_result = self.call_resolved_target(
            current_frame,
            function_target,
            this_object,
            argument_array,
            attribute_description.line_number,
        );
        current_frame.function_handle = saved_handle;
        self.active_unit_path = saved_active_path;
        call_result
    }

    /// Runs `body` with the frame's class scope set to `scope_class`, as
    /// if code of that class ran it (visibility checks pass for its
    /// members).
    pub(super) fn run_in_class_scope<ResultType>(
        &mut self,
        current_frame: &mut CallFrame,
        scope_class: Rc<RuntimeClass>,
        body: impl FnOnce(&mut Self, &mut CallFrame) -> ResultType,
    ) -> ResultType {
        let saved_scope = current_frame.scope_class.replace(scope_class.clone());
        let saved_static = current_frame.static_class.replace(scope_class);
        let body_result = body(self, current_frame);
        current_frame.scope_class = saved_scope;
        current_frame.static_class = saved_static;
        body_result
    }

    /// A function's `static` variables in declaration order, with their
    /// current values (null before the first call sets them).
    pub(super) fn collect_static_variables(
        &self,
        function_target: &FunctionTarget,
    ) -> Vec<(PhpString, PhpValue)> {
        let Some(resolved_target) = self.resolve_function_target(function_target) else {
            return Vec::new();
        };
        let CallTarget::User(function_handle) = &resolved_target.call_target else {
            return Vec::new();
        };
        let static_scope_id = match (&resolved_target.runtime_method, function_target) {
            (Some(runtime_method), _) => runtime_method.static_scope_id,
            (None, FunctionTarget::ClosureObject(closure_object)) => {
                read_closure_data(closure_object).map_or(u32::MAX, |native_payload| {
                    downcast_closure(&native_payload).static_scope_id
                })
            }
            _ => u32::MAX,
        };
        let compiled_function = function_handle.get_function();
        let (script_key, function_key) = function_handle.get_cache_key();
        compiled_function
            .instruction_items
            .iter()
            .filter_map(|instruction| match instruction {
                nphp_compiler::bytecode::Instruction::BindStatic {
                    variable_slot,
                    static_index,
                    ..
                } => {
                    let variable_name = compiled_function
                        .variable_name_items
                        .get(*variable_slot as usize)?;
                    let static_value = match self.static_cell_map.get(&(
                        script_key,
                        function_key,
                        *static_index,
                        static_scope_id,
                    )) {
                        Some(static_cell) => static_cell.get_value(),
                        // Before the first call: a constant initial value.
                        None => find_static_constant(compiled_function, *static_index),
                    };
                    Some((PhpString::from(&variable_name[..]), static_value))
                }
                _ => None,
            })
            .collect()
    }

    /// A parameter's default value, computed by its initializer in the
    /// function's class scope.
    pub(super) fn evaluate_target_default(
        &mut self,
        current_frame: &mut CallFrame,
        function_target: &FunctionTarget,
        parameter_index: usize,
        line_number: u32,
    ) -> Result<Option<PhpValue>, RaisedError> {
        let Some(resolved_target) = self.resolve_function_target(function_target) else {
            return Ok(None);
        };
        let CallTarget::User(function_handle) = &resolved_target.call_target else {
            return Ok(None);
        };
        let Some(initializer_index) = function_handle
            .get_function()
            .parameter_items
            .get(parameter_index)
            .and_then(|parameter_info| parameter_info.default_initializer_index)
        else {
            return Ok(None);
        };
        let initializer_handle = FunctionHandle {
            compiled_script: function_handle.compiled_script.clone(),
            function_index: Some(initializer_index),
            unit_path: function_handle.unit_path.clone(),
        };
        let scope_class = match &resolved_target.runtime_method {
            Some(runtime_method) => self
                .class_items
                .get(runtime_method.declaring_class_id as usize)
                .cloned(),
            None => resolved_target.method_class.clone(),
        };
        let pending_call = PendingCall {
            call_target: CallTarget::User(initializer_handle),
            display_name: Vec::new(),
            positional_items: Vec::new(),
            named_items: Vec::new(),
            method_context: scope_class.map(|scope_class| MethodContext {
                this_object: None,
                static_scope_id: scope_class.class_id,
                scope_class: scope_class.clone(),
                static_class: scope_class,
                hook_property_name: None,
            }),
            magic_name: None,
            captured_items: Vec::new(),
            function_label: None,
        };
        self.run_nested_call(Some(current_frame), pending_call, line_number)
            .map(Some)
    }

    /// Calls a function, method or closure, whatever its visibility, with
    /// the arguments of an array (string keys are named arguments).
    pub(super) fn call_resolved_target(
        &mut self,
        current_frame: &mut CallFrame,
        function_target: &FunctionTarget,
        this_object: Option<ObjectHandle>,
        argument_array: &PhpArray,
        line_number: u32,
    ) -> Result<PhpValue, RaisedError> {
        let mut pending_call = match function_target {
            FunctionTarget::NamedFunction(function_name) => {
                let name_bytes = function_name.get_byte_slice();
                let name_bytes = name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes);
                let Some(call_target) = self.find_call_target(name_bytes) else {
                    return Ok(PhpValue::Null);
                };
                PendingCall {
                    call_target,
                    display_name: name_bytes.to_vec(),
                    positional_items: Vec::new(),
                    named_items: Vec::new(),
                    method_context: None,
                    magic_name: None,
                    captured_items: Vec::new(),
                    function_label: None,
                }
            }
            FunctionTarget::ClosureObject(closure_object) => {
                let Some(native_payload) = read_closure_data(closure_object) else {
                    return Ok(PhpValue::Null);
                };
                self.make_closure_call(downcast_closure(&native_payload))
            }
            FunctionTarget::ClassMethod { .. } | FunctionTarget::PropertyHook { .. } => {
                let Some(resolved_target) = self.resolve_function_target(function_target) else {
                    return Ok(PhpValue::Null);
                };
                let Some(runtime_method) = resolved_target.runtime_method else {
                    return Ok(PhpValue::Null);
                };
                // `Closure::__invoke()`, `call()` and `fromCallable()` are
                // handled where a call is made: call them as a callable.
                if let MethodBody::Builtin(
                    BuiltinFunction::ClosureInvoke
                    | BuiltinFunction::ClosureCall
                    | BuiltinFunction::ClosureFromCallable,
                ) = runtime_method.method_body
                {
                    let mut argument_items = Vec::new();
                    for (_, element_value) in argument_array.iterate_entry_items() {
                        argument_items.push(element_value.clone());
                    }
                    let callable_value = match (&this_object, &runtime_method.method_body) {
                        (
                            Some(closure_object),
                            MethodBody::Builtin(BuiltinFunction::ClosureInvoke),
                        ) => PhpValue::Object(closure_object.clone()),
                        (Some(closure_object), _) => PhpValue::Array(PhpArray::create_list(vec![
                            PhpValue::Object(closure_object.clone()),
                            PhpValue::String(runtime_method.method_name.clone()),
                        ])),
                        (None, _) => PhpValue::String(PhpString::from(
                            format!(
                                "Closure::{}",
                                runtime_method.method_name.convert_to_lossy_text()
                            )
                            .as_str(),
                        )),
                    };
                    return self.call_callable_value(
                        Some(current_frame),
                        &callable_value,
                        argument_items,
                        line_number,
                    );
                }
                let called_class = match &this_object {
                    Some(this_object) if !runtime_method.is_static => {
                        self.get_object_class(this_object)
                    }
                    _ => match resolved_target.method_class {
                        Some(method_class) => method_class,
                        None => return Ok(PhpValue::Null),
                    },
                };
                self.make_method_call(
                    &runtime_method,
                    (!runtime_method.is_static).then_some(this_object).flatten(),
                    called_class,
                    Vec::new(),
                )
            }
        };
        for (array_key, element_value) in argument_array.iterate_entry_items() {
            match array_key {
                ArrayKey::Int(_) => {
                    if !pending_call.named_items.is_empty() {
                        return Err(ThrownError::create_error(
                            "Error",
                            "Cannot use positional argument after named argument during unpacking"
                                .to_string(),
                        )
                        .into());
                    }
                    pending_call.positional_items.push(element_value.clone());
                }
                ArrayKey::String(argument_name) => pending_call
                    .named_items
                    .push((argument_name.get_byte_slice().into(), element_value.clone())),
            }
        }
        self.run_nested_call(Some(current_frame), pending_call, line_number)
    }

    /// A `Closure` for a function or method.
    pub(super) fn make_resolved_closure(
        &mut self,
        function_target: &FunctionTarget,
        this_object: Option<ObjectHandle>,
    ) -> Option<PhpValue> {
        match function_target {
            FunctionTarget::ClosureObject(closure_object) => {
                Some(PhpValue::Object(closure_object.clone()))
            }
            FunctionTarget::NamedFunction(function_name) => {
                let name_bytes = function_name.get_byte_slice();
                let name_bytes = name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes);
                let call_target = self.find_call_target(name_bytes)?;
                let display_name = match &call_target {
                    CallTarget::User(function_handle) => {
                        function_handle.get_function().function_name.to_vec()
                    }
                    _ => name_bytes.to_vec(),
                };
                Some(self.make_callable_closure(PendingCall {
                    call_target,
                    display_name,
                    positional_items: Vec::new(),
                    named_items: Vec::new(),
                    method_context: None,
                    magic_name: None,
                    captured_items: Vec::new(),
                    function_label: None,
                }))
            }
            FunctionTarget::ClassMethod { .. } | FunctionTarget::PropertyHook { .. } => {
                let resolved_target = self.resolve_function_target(function_target)?;
                let runtime_method = resolved_target.runtime_method?;
                if let MethodBody::Builtin(BuiltinFunction::ClosureInvoke) =
                    runtime_method.method_body
                    && let Some(closure_object) = &this_object
                {
                    return Some(PhpValue::Object(closure_object.clone()));
                }
                let called_class = match &this_object {
                    Some(this_object) => self.get_object_class(this_object),
                    None => resolved_target.method_class?,
                };
                let pending_call = self.make_method_call(
                    &runtime_method,
                    (!runtime_method.is_static).then_some(this_object).flatten(),
                    called_class,
                    Vec::new(),
                );
                Some(self.make_callable_closure(pending_call))
            }
        }
    }

    /// Whether an object's property has a value (a typed property starts
    /// without one).
    pub(super) fn check_object_property_initialized(
        &self,
        object_handle: &ObjectHandle,
        scope_class: &Rc<RuntimeClass>,
        property_name: &[u8],
    ) -> bool {
        let object_class = self.get_object_class(object_handle);
        // The scope's own private property, else the visible one.
        let table_key = scope_class
            .property_map
            .get(property_name)
            .filter(|runtime_property| {
                runtime_property.declaring_class_id == scope_class.class_id
                    && object_class
                        .ancestor_name_set
                        .contains(&scope_class.lower_name)
            })
            .or_else(|| object_class.property_map.get(property_name))
            .map(|runtime_property| runtime_property.table_key.clone())
            .unwrap_or_else(|| PhpString::from(property_name));
        object_handle
            .read_property(&table_key)
            .is_some_and(|property_value| !matches!(property_value, PhpValue::Uninitialized))
    }

    /// `get_class_vars()` (php-src's `add_class_vars()`): the declared
    /// defaults of the properties `scope_class` can see, the instance ones
    /// first, then the static ones; a typed property without a default is
    /// null.
    pub(super) fn collect_class_vars(
        &mut self,
        current_frame: &mut CallFrame,
        runtime_class: &Rc<RuntimeClass>,
        scope_class: Option<&Rc<RuntimeClass>>,
        line_number: u32,
    ) -> Result<PhpArray, RaisedError> {
        self.ensure_class_initialized(current_frame, runtime_class, line_number)?;
        let mut class_chain_items = vec![runtime_class.clone()];
        while let Some(parent_class) = class_chain_items
            .last()
            .and_then(|last_class| last_class.parent_class.clone())
        {
            class_chain_items.push(parent_class);
        }
        let default_table = runtime_class
            .default_table
            .borrow()
            .clone()
            .unwrap_or_default();
        let mut class_var_items = PhpArray::create_empty();
        for chain_class in &class_chain_items {
            let mut own_properties: Vec<_> = chain_class
                .property_map
                .values()
                .filter(|runtime_property| {
                    runtime_property.declaring_class_id == chain_class.class_id
                })
                .cloned()
                .collect();
            own_properties.sort_by_key(|runtime_property| runtime_property.declaration_index);
            for runtime_property in own_properties {
                let name_key = ArrayKey::String(runtime_property.property_name.clone());
                if runtime_property.is_virtual || class_var_items.get_value(&name_key).is_some() {
                    continue;
                }
                let is_visible = match runtime_property.visibility {
                    MemberVisibility::Public => true,
                    MemberVisibility::Private => scope_class.is_some_and(|scope_class| {
                        scope_class.class_id == runtime_property.declaring_class_id
                    }),
                    MemberVisibility::Protected => {
                        self.is_protected_visible(runtime_property.root_class_id, scope_class)
                    }
                };
                if !is_visible {
                    continue;
                }
                let default_value = match default_table
                    .get_value(&ArrayKey::String(runtime_property.table_key.clone()))
                {
                    Some(PhpValue::Uninitialized) | None => PhpValue::Null,
                    Some(property_value) => property_value.clone(),
                };
                class_var_items.set_value(name_key, default_value);
            }
        }
        for chain_class in &class_chain_items {
            let mut own_statics: Vec<_> = chain_class
                .static_property_map
                .iter()
                .filter(|(_, static_property)| {
                    static_property.declaring_class_id == chain_class.class_id
                })
                .map(|(property_name, static_property)| {
                    (PhpString::from(&property_name[..]), static_property.clone())
                })
                .collect();
            own_statics.sort_by_key(|(_, static_property)| static_property.declaration_index);
            for (property_name, static_property) in own_statics {
                let name_key = ArrayKey::String(property_name);
                if class_var_items.get_value(&name_key).is_some()
                    || !self.is_member_visible(
                        static_property.visibility,
                        static_property.declaring_class_id,
                        scope_class,
                    )
                {
                    continue;
                }
                let default_value = match &static_property.initializer_handle {
                    Some(initializer_handle) => self.run_initializer(
                        current_frame,
                        initializer_handle,
                        chain_class.clone(),
                        line_number,
                    )?,
                    None => PhpValue::Null,
                };
                class_var_items.set_value(name_key, default_value);
            }
        }
        Ok(class_var_items)
    }

    /// `ReflectionClass::getDefaultProperties()`.
    pub(super) fn collect_default_properties(
        &mut self,
        current_frame: &mut CallFrame,
        runtime_class: &Rc<RuntimeClass>,
        line_number: u32,
    ) -> Result<PhpArray, RaisedError> {
        self.ensure_class_initialized(current_frame, runtime_class, line_number)?;
        let mut default_items = PhpArray::create_empty();
        let property_order = self.collect_property_order(runtime_class);
        // A static property's declared default, not its current value.
        for property_name in &property_order {
            let Some(static_property) = runtime_class
                .static_property_map
                .get(property_name.get_byte_slice())
                .cloned()
            else {
                continue;
            };
            let default_value = match &static_property.initializer_handle {
                Some(initializer_handle) => {
                    let declaring_class = self
                        .class_items
                        .get(static_property.declaring_class_id as usize)
                        .cloned()
                        .unwrap_or_else(|| runtime_class.clone());
                    self.run_initializer(
                        current_frame,
                        initializer_handle,
                        declaring_class,
                        line_number,
                    )?
                }
                None if static_property.property_type.is_some() => continue,
                None => PhpValue::Null,
            };
            default_items.set_value(ArrayKey::String(property_name.clone()), default_value);
        }
        let default_table = runtime_class
            .default_table
            .borrow()
            .clone()
            .unwrap_or_default();
        for property_name in &property_order {
            let Some(runtime_property) = runtime_class
                .property_map
                .get(property_name.get_byte_slice())
            else {
                continue;
            };
            if runtime_property.is_virtual {
                continue;
            }
            if let Some(property_value) =
                default_table.get_value(&ArrayKey::String(runtime_property.table_key.clone()))
                && !matches!(property_value, PhpValue::Uninitialized)
            {
                default_items.set_value(
                    ArrayKey::String(property_name.clone()),
                    property_value.clone(),
                );
            }
        }
        Ok(default_items)
    }

    /// A static property's value cell, after the class's statics are set
    /// up.
    pub(super) fn find_reflected_static(
        &mut self,
        current_frame: &mut CallFrame,
        runtime_class: &Rc<RuntimeClass>,
        property_name: &[u8],
        line_number: u32,
    ) -> Result<Option<Rc<super::class_registry::RuntimeStaticProperty>>, RaisedError> {
        self.ensure_class_initialized(current_frame, runtime_class, line_number)?;
        Ok(runtime_class
            .static_property_map
            .get(property_name)
            .cloned())
    }

    /// Sets a static property as code of its class would (its type is
    /// checked).
    pub(super) fn write_reflected_static(
        &mut self,
        current_frame: &mut CallFrame,
        runtime_class: &Rc<RuntimeClass>,
        property_name: &[u8],
        new_value: PhpValue,
        is_strict: bool,
        line_number: u32,
    ) -> Result<bool, RaisedError> {
        let Some(static_property) =
            self.find_reflected_static(current_frame, runtime_class, property_name, line_number)?
        else {
            return Ok(false);
        };
        let new_value = match &static_property.property_type {
            Some(property_type) => {
                let declaring_class = self
                    .find_class(static_property.declaring_class_name.get_byte_slice())
                    .unwrap_or_else(|| runtime_class.clone());
                let type_scope = super::type_operation::TypeScope {
                    self_class: Some(declaring_class.clone()),
                    static_class: Some(declaring_class.clone()),
                };
                match self.coerce_to_type(
                    Some(current_frame),
                    property_type,
                    new_value.clone(),
                    &type_scope,
                    is_strict,
                )? {
                    Some(coerced_value) => coerced_value,
                    None => {
                        let type_text = self.format_type_text(property_type, &type_scope);
                        return Err(ThrownError::create_error(
                            "TypeError",
                            format!(
                                "Cannot assign {} to property {}::${} of type {type_text}",
                                super::object_operation::describe_value_type(&new_value),
                                declaring_class.get_name_text(),
                                String::from_utf8_lossy(property_name)
                            ),
                        )
                        .into());
                    }
                }
            }
            None => new_value,
        };
        static_property.value_cell.borrow().set_value(new_value);
        Ok(true)
    }
}

/// What computes an attribute's arguments (an `AttributeSource`).
struct AttributeArguments {
    arguments_handle: Option<FunctionHandle>,
    scope_class: Option<Rc<RuntimeClass>>,
    /// The file it is written in (its unit's top level): where its
    /// constructor is called from.
    unit_handle: FunctionHandle,
}

/// A target resolved to what runs.
struct ResolvedTarget {
    call_target: CallTarget,
    runtime_method: Option<Rc<RuntimeMethod>>,
    /// The method's class (the one named), or a closure's scope.
    method_class: Option<Rc<RuntimeClass>>,
    /// A closure's name (`{closure:/path/file.php:3}`).
    closure_label: Option<PhpString>,
}

/// The constant a `static $x = ...;` starts with, else null (an
/// expression is only computed by the first call).
fn find_static_constant(
    compiled_function: &nphp_compiler::bytecode::CompiledFunction,
    static_index: u32,
) -> PhpValue {
    compiled_function
        .instruction_items
        .iter()
        .find_map(|instruction| match instruction {
            nphp_compiler::bytecode::Instruction::InitializeStatic {
                static_index: initialized_index,
                value_operand: nphp_compiler::bytecode::Operand::Constant(constant_index),
                ..
            } if *initialized_index == static_index => compiled_function
                .constant_items
                .get(*constant_index as usize)
                .map(super::convert_constant_value),
            _ => None,
        })
        .unwrap_or(PhpValue::Null)
}

fn convert_member_access(visibility: MemberVisibility) -> MemberAccess {
    match visibility {
        MemberVisibility::Public => MemberAccess::PublicAccess,
        MemberVisibility::Protected => MemberAccess::ProtectedAccess,
        MemberVisibility::Private => MemberAccess::PrivateAccess,
    }
}

/// A type with `self` and `parent` written as the classes they mean.
fn describe_scoped_type(
    type_decl: &TypeDecl,
    type_class: Option<&Rc<RuntimeClass>>,
) -> TypeDescription {
    let Some(type_class) = type_class else {
        return describe_type(type_decl);
    };
    let mut resolved_type = type_decl.clone();
    for class_item in &mut resolved_type.class_items {
        if let ClassTypeItem::Named(class_name) = class_item {
            if class_name.eq_ignore_ascii_case(b"self") {
                *class_name = type_class.class_name.get_byte_slice().into();
            } else if class_name.eq_ignore_ascii_case(b"parent")
                && let Some(parent_class) = &type_class.parent_class
            {
                *class_name = parent_class.class_name.get_byte_slice().into();
            }
        }
    }
    describe_type(&resolved_type)
}

/// A type as php-src's reflection sees it: class parts first, then the
/// built-in ones in php-src's order (`ReflectionUnionType::getTypes()`).
pub(super) fn describe_type(type_decl: &TypeDecl) -> TypeDescription {
    let type_text =
        type_decl.format_type(&|class_name| get_display_class_name(&PhpString::from(class_name)));
    let type_mask = type_decl.type_mask;
    let mut part_items: Vec<nphp_ext_api::TypePart> = type_decl
        .class_items
        .iter()
        .map(|class_item| match class_item {
            ClassTypeItem::Named(class_name) => {
                TypePart::ClassPart(PhpString::from(&class_name[..]))
            }
            ClassTypeItem::Intersection(name_items) => TypePart::IntersectionPart(
                name_items
                    .iter()
                    .map(|class_name| PhpString::from(&class_name[..]))
                    .collect(),
            ),
        })
        .collect();
    if type_mask & TypeDecl::MIXED_FLAG != 0 {
        part_items.push(TypePart::BuiltinPart("mixed"));
    } else {
        for (part_mask, part_name) in [
            (TypeDecl::STATIC_MASK, "static"),
            (TypeDecl::CALLABLE_MASK, "callable"),
            (TypeDecl::OBJECT_MASK, "object"),
            (TypeDecl::ARRAY_MASK, "array"),
            (TypeDecl::STRING_MASK, "string"),
            (TypeDecl::INT_MASK, "int"),
            (TypeDecl::FLOAT_MASK, "float"),
            (TypeDecl::VOID_MASK, "void"),
            (TypeDecl::NEVER_MASK, "never"),
        ] {
            if type_mask & part_mask != 0 {
                part_items.push(TypePart::BuiltinPart(part_name));
            }
        }
        if type_mask & TypeDecl::BOOL_MASK == TypeDecl::BOOL_MASK {
            part_items.push(TypePart::BuiltinPart("bool"));
        } else if type_mask & TypeDecl::TRUE_MASK != 0 {
            part_items.push(TypePart::BuiltinPart("true"));
        } else if type_mask & TypeDecl::FALSE_MASK != 0 {
            part_items.push(TypePart::BuiltinPart("false"));
        }
        if type_mask & TypeDecl::NULL_MASK != 0 {
            part_items.push(TypePart::BuiltinPart("null"));
        }
    }
    TypeDescription {
        type_text,
        allows_null: type_mask & TypeDecl::NULL_MASK != 0 || type_mask & TypeDecl::MIXED_FLAG != 0,
        part_items,
    }
}

/// `Attribute::TARGET_CONSTANT`.
const ATTRIBUTE_TARGET_CONSTANT: i64 = 64;

impl ScriptRunner<'_> {
    /// `ReflectionConstant`'s view of a global constant.
    pub(super) fn describe_global_constant_name(
        &self,
        constant_name: &[u8],
    ) -> Option<GlobalConstantDescription> {
        let constant_name = constant_name.strip_prefix(b"\\").unwrap_or(constant_name);
        let constant_value = self.find_constant(constant_name)?;
        let normalized_name = super::normalize_constant_name(constant_name);
        let constant_origin = self.constant_origin_map.get(&normalized_name);
        let attribute_items = constant_origin
            .and_then(|constant_origin| constant_origin.attribute_source.as_ref())
            .map(|(unit_handle, attribute_items)| {
                self.describe_attribute_items(
                    attribute_items,
                    &unit_handle.compiled_script,
                    &unit_handle.unit_path,
                    None,
                    ATTRIBUTE_TARGET_CONSTANT,
                )
            })
            .unwrap_or_default();
        Some(GlobalConstantDescription {
            constant_name: match constant_origin {
                Some(constant_origin) => constant_origin.declared_name.clone(),
                None => PhpString::from(constant_name),
            },
            constant_value,
            is_deprecated: self.deprecated_constant_map.contains_key(&normalized_name),
            file_path: constant_origin
                .and_then(|constant_origin| constant_origin.file_path.as_deref())
                .map(str::to_string),
            extension_name: match constant_origin {
                Some(constant_origin) if constant_origin.file_path.is_some() => None,
                Some(constant_origin) => Some(
                    constant_origin
                        .extension_name
                        .unwrap_or(CORE_EXTENSION_NAME)
                        .to_string(),
                ),
                None => Some(CORE_EXTENSION_NAME.to_string()),
            },
            attribute_items,
        })
    }

    /// `ReflectionExtension`'s view of a loaded extension.
    pub(super) fn describe_extension_name(
        &self,
        extension_name: &str,
    ) -> Option<ExtensionDescription> {
        let extension_module =
            self.vm_setting
                .extension_items
                .iter()
                .copied()
                .find(|extension_module| {
                    extension_module
                        .extension_name
                        .eq_ignore_ascii_case(extension_name)
                })?;
        let compiled_stub = self.loaded_unit_items.iter().find(|compiled_script| {
            self.extension_registry
                .stub_module_map
                .get(&(Arc::as_ptr(compiled_script) as usize))
                .is_some_and(|stub_module| std::ptr::eq(*stub_module, extension_module))
        });
        let mut function_name_items = Vec::new();
        let mut class_name_items = Vec::new();
        if let Some(compiled_stub) = compiled_stub {
            for function_index in &compiled_stub.early_function_items {
                if let Some(compiled_function) =
                    compiled_stub.function_items.get(*function_index as usize)
                {
                    // Only the functions nphp has (the others aren't
                    // written yet, and don't exist).
                    let lower_name = compiled_function.function_name.to_ascii_lowercase();
                    if self.find_call_target(&lower_name).is_none() {
                        continue;
                    }
                    function_name_items.push(PhpString::from(&compiled_function.function_name[..]));
                }
            }
            for compiled_class in &compiled_stub.class_items {
                if !compiled_class.is_anonymous {
                    class_name_items.push(PhpString::from(&compiled_class.class_name[..]));
                }
            }
        }
        // The constants in the order they were declared.
        let mut origin_items: Vec<(&Vec<u8>, &super::ConstantOrigin)> = self
            .constant_origin_map
            .iter()
            .filter(|(_, constant_origin)| {
                constant_origin.file_path.is_none()
                    && constant_origin.extension_name == Some(extension_module.extension_name)
            })
            .collect();
        origin_items.sort_by_key(|(_, constant_origin)| constant_origin.declaration_index);
        let constant_items = origin_items
            .into_iter()
            .filter_map(|(normalized_name, constant_origin)| {
                Some((
                    constant_origin.declared_name.clone(),
                    self.constant_map.get(normalized_name)?.clone(),
                ))
            })
            .collect();
        let ini_items = extension_module
            .ini_items
            .iter()
            .map(|ini_entry| {
                (
                    ini_entry.setting_name.to_string(),
                    self.ini_store
                        .read_value(ini_entry.setting_name)
                        .unwrap_or_else(|| PhpString::from(ini_entry.default_value)),
                )
            })
            .collect();
        Some(ExtensionDescription {
            extension_name: extension_module.extension_name.to_string(),
            extension_version: extension_module.extension_version.to_string(),
            function_name_items,
            class_name_items,
            constant_items,
            ini_items,
        })
    }
}
