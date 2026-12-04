//! Method signature compatibility.
//!
//! A method that overrides another (from the parent class or an
//! interface) must accept everything the other accepts and return what it
//! promises (php-src's `zend_do_perform_implementation_check`): no more
//! required parameters, at least as many parameters, the same by-reference
//! parameters, parameter types that are supertypes (contravariance) and a
//! return type that is a subtype (covariance). Otherwise PHP stops with
//! "Declaration of B::f(...) must be compatible with A::f(...)".
//!
//! A type naming a class that isn't declared yet can't be compared; such
//! a check is skipped rather than reported.
//!
//! A built-in method's return type may be tentative (PHP 8.1+,
//! `Iterator::current(): mixed`): an override whose return type is
//! missing or incompatible, but is otherwise compatible, gets the
//! deprecation "Return type of A::current() should either be compatible
//! with Iterator::current(): mixed, or the #[\ReturnTypeWillChange]
//! attribute should be used to temporarily suppress the notice" instead
//! (none with that attribute). Built-in classes aren't checked.

use std::rc::Rc;

use nphp_compiler::bytecode::{
    ClassFlavor, ClassTypeItem, CompiledFunction, MemberVisibility, ParameterInfo, TypeDecl,
};

use super::ScriptRunner;
use super::class_registry::{MethodBody, RuntimeClass, RuntimeMethod, get_display_class_name};

/// How a method's signature compares with the one it overrides
/// (php-src's `inheritance_status`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum InheritanceStatus {
    Compatible,
    Incompatible,
    /// Only the return type differs from a tentative one: a deprecation.
    TentativeMismatch,
    /// A class in the types isn't declared.
    Unresolved,
}

impl ScriptRunner<'_> {
    /// Checks the methods of a class just linked against the ones they
    /// override. Returns the deprecations to report (message and line),
    /// or the fatal error and its line.
    pub(super) fn check_method_signatures(
        &self,
        runtime_class: &RuntimeClass,
        trait_items: &[Rc<RuntimeClass>],
    ) -> Result<Vec<(String, u32)>, (String, u32)> {
        let mut deprecation_items = Vec::new();
        if runtime_class.class_flavor == ClassFlavor::Trait {
            return Ok(deprecation_items);
        }
        let interface_items: Vec<Rc<RuntimeClass>> = runtime_class
            .ancestor_name_set
            .iter()
            .filter(|ancestor_name| **ancestor_name != runtime_class.lower_name)
            .filter_map(|ancestor_name| self.find_class(ancestor_name))
            .filter(|ancestor_class| ancestor_class.class_flavor == ClassFlavor::Interface)
            .collect();
        for lower_name in &runtime_class.method_order_items {
            let Some(child_method) = runtime_class.method_map.get(lower_name) else {
                continue;
            };
            let MethodBody::Compiled(child_handle) = &child_method.method_body else {
                continue;
            };
            // Built-in classes are consistent with their interfaces.
            if child_handle.get_function().is_internal {
                continue;
            }
            let is_own_method = child_method.declaring_class_id == runtime_class.class_id;
            let mut prototype_items: Vec<Rc<RuntimeMethod>> = Vec::new();
            if child_method.declaring_class_id == runtime_class.class_id
                && let Some(parent_class) = &runtime_class.parent_class
                && let Some(parent_method) = parent_class.method_map.get(lower_name)
                && !Rc::ptr_eq(parent_method, child_method)
            {
                prototype_items.push(parent_method.clone());
            }
            for interface_class in &interface_items {
                // The parent's methods were checked against the interfaces
                // it implements: a method here is checked against the
                // parent's.
                let is_parent_interface =
                    runtime_class
                        .parent_class
                        .as_ref()
                        .is_some_and(|parent_class| {
                            parent_class
                                .ancestor_name_set
                                .contains(&interface_class.lower_name)
                        });
                if is_parent_interface {
                    continue;
                }
                if let Some(interface_method) = interface_class.method_map.get(lower_name)
                    && !Rc::ptr_eq(interface_method, child_method)
                    && interface_method.declaring_class_id == interface_class.class_id
                {
                    prototype_items.push(interface_method.clone());
                }
            }
            // A trait's abstract method must be implemented compatibly.
            for trait_class in trait_items {
                if let Some(trait_method) = trait_class.method_map.get(lower_name)
                    && trait_method.is_abstract
                    && !child_method.is_abstract
                {
                    prototype_items.push(trait_method.clone());
                }
            }
            for prototype_method in prototype_items {
                let MethodBody::Compiled(prototype_handle) = &prototype_method.method_body else {
                    continue;
                };
                if prototype_method.visibility == MemberVisibility::Private
                    && !prototype_method.is_abstract
                {
                    continue;
                }
                // A trait's `self` is the class using it.
                let prototype_class =
                    if self.class_items[prototype_method.declaring_class_id as usize].class_flavor
                        == ClassFlavor::Trait
                    {
                        runtime_class
                    } else {
                        &self.class_items[prototype_method.declaring_class_id as usize]
                    };
                // A constructor is only checked against an abstract one.
                if lower_name == b"__construct"
                    && !prototype_method.is_abstract
                    && prototype_class.class_flavor != ClassFlavor::Interface
                {
                    continue;
                }
                let child_function = child_handle.get_function();
                let prototype_function = prototype_handle.get_function();
                let signature_check = SignatureCheck {
                    runner: self,
                    child_class: runtime_class,
                    prototype_class,
                };
                let inheritance_status =
                    signature_check.check_compatible(child_function, prototype_function);
                if matches!(
                    inheritance_status,
                    InheritanceStatus::Compatible | InheritanceStatus::Unresolved
                ) {
                    continue;
                }
                let has_will_change_attribute =
                    child_function.attribute_items.iter().any(|attribute_info| {
                        attribute_info
                            .attribute_name
                            .eq_ignore_ascii_case(b"ReturnTypeWillChange")
                    });
                if inheritance_status == InheritanceStatus::TentativeMismatch
                    && has_will_change_attribute
                {
                    continue;
                }
                let child_class_text = if is_own_method {
                    runtime_class.get_name_text()
                } else {
                    get_display_class_name(&child_method.declaring_class_name)
                };
                let child_text = format_declaration(
                    &child_class_text,
                    &child_method.method_name.convert_to_lossy_text(),
                    child_function,
                    runtime_class,
                );
                let prototype_text = format_declaration(
                    &get_display_class_name(&prototype_method.declaring_class_name),
                    &prototype_method.method_name.convert_to_lossy_text(),
                    prototype_function,
                    prototype_class,
                );
                if inheritance_status == InheritanceStatus::TentativeMismatch {
                    deprecation_items.push((
                        format!(
                            "Return type of {child_text} should either be compatible with {prototype_text}, or the #[\\ReturnTypeWillChange] attribute should be used to temporarily suppress the notice"
                        ),
                        child_function.declared_line,
                    ));
                    continue;
                }
                return Err((
                    format!("Declaration of {child_text} must be compatible with {prototype_text}"),
                    if is_own_method {
                        child_function.declared_line
                    } else {
                        runtime_class.declared_line
                    },
                ));
            }
        }
        self.check_property_overrides(runtime_class, &interface_items)?;
        self.check_constant_types(runtime_class, &interface_items)?;
        Ok(deprecation_items)
    }

    /// `#[\Override]` on a property: a parent or interface property of
    /// that name must exist.
    fn check_property_overrides(
        &self,
        runtime_class: &RuntimeClass,
        interface_items: &[Rc<RuntimeClass>],
    ) -> Result<(), (String, u32)> {
        for runtime_property in &runtime_class.layout_items {
            if !runtime_property.has_override_attribute
                || runtime_property.declaring_class_id != runtime_class.class_id
            {
                continue;
            }
            let property_name = runtime_property.property_name.get_byte_slice();
            let in_parent = runtime_class
                .parent_class
                .as_ref()
                .is_some_and(|parent_class| {
                    parent_class
                        .property_map
                        .get(property_name)
                        .is_some_and(|parent_property| {
                            parent_property.visibility != MemberVisibility::Private
                        })
                });
            // An interface's property is known by its hooks.
            let hook_prefix =
                format!("${}::", String::from_utf8_lossy(property_name)).to_ascii_lowercase();
            let in_interface = interface_items.iter().any(|interface_class| {
                interface_class.property_map.contains_key(property_name)
                    || interface_class
                        .method_map
                        .keys()
                        .any(|method_name| method_name.starts_with(hook_prefix.as_bytes()))
            });
            if !in_parent && !in_interface {
                return Err((
                    format!(
                        "{}::${} has #[\\Override] attribute, but no matching parent property exists",
                        runtime_class.get_name_text(),
                        runtime_property.property_name.convert_to_lossy_text()
                    ),
                    runtime_class.declared_line,
                ));
            }
        }
        Ok(())
    }

    /// A typed class constant keeps a compatible type where it is
    /// redeclared: "Type of B::X must be compatible with A::X of type int".
    fn check_constant_types(
        &self,
        runtime_class: &RuntimeClass,
        interface_items: &[Rc<RuntimeClass>],
    ) -> Result<(), (String, u32)> {
        for (constant_name, runtime_constant) in &runtime_class.constant_map {
            if runtime_constant.declaring_class_id != runtime_class.class_id {
                continue;
            }
            let parent_items = runtime_class
                .parent_class
                .iter()
                .chain(interface_items.iter())
                .filter_map(|ancestor_class| ancestor_class.constant_map.get(constant_name))
                .filter(|parent_constant| parent_constant.visibility != MemberVisibility::Private);
            for parent_constant in parent_items {
                let Some(parent_type) = &parent_constant.constant_type else {
                    continue;
                };
                let parent_class = &self.class_items[parent_constant.declaring_class_id as usize];
                let signature_check = SignatureCheck {
                    runner: self,
                    child_class: runtime_class,
                    prototype_class: parent_class,
                };
                let is_compatible = match &runtime_constant.constant_type {
                    None => Some(false),
                    Some(child_type) => signature_check.check_subtype(
                        child_type,
                        runtime_class,
                        parent_type,
                        parent_class,
                    ),
                };
                if is_compatible == Some(false) {
                    let type_text = parent_type.format_type(&|class_name| match class_name {
                        b"self" => parent_class.get_name_text(),
                        _ => get_display_class_name(&nphp_runtime::PhpString::from(class_name)),
                    });
                    return Err((
                        format!(
                            "Type of {}::{} must be compatible with {}::{} of type {type_text}",
                            runtime_class.get_name_text(),
                            String::from_utf8_lossy(constant_name),
                            parent_class.get_name_text(),
                            String::from_utf8_lossy(constant_name)
                        ),
                        runtime_class.declared_line,
                    ));
                }
            }
        }
        Ok(())
    }
}

/// One comparison: the overriding method's class and the overridden
/// one's (for `self` and `parent`).
struct SignatureCheck<'check, 'run> {
    runner: &'check ScriptRunner<'run>,
    child_class: &'check RuntimeClass,
    prototype_class: &'check RuntimeClass,
}

impl SignatureCheck<'_, '_> {
    /// Whether `child` may override `prototype` (php-src's
    /// `zend_do_perform_implementation_check`).
    fn check_compatible(
        &self,
        child_function: &CompiledFunction,
        prototype_function: &CompiledFunction,
    ) -> InheritanceStatus {
        let child_items = &child_function.parameter_items;
        let prototype_items = &prototype_function.parameter_items;
        let count_required = |parameter_items: &[ParameterInfo]| {
            parameter_items
                .iter()
                .filter(|parameter_info| !parameter_info.is_optional && !parameter_info.is_variadic)
                .count()
        };
        if count_required(child_items) > count_required(prototype_items) {
            return InheritanceStatus::Incompatible;
        }
        let child_variadic = child_items
            .last()
            .filter(|parameter_info| parameter_info.is_variadic);
        let prototype_variadic = prototype_items
            .last()
            .filter(|parameter_info| parameter_info.is_variadic);
        if prototype_variadic.is_some() && child_variadic.is_none() {
            return InheritanceStatus::Incompatible;
        }
        let child_count = child_items.len() - usize::from(child_variadic.is_some());
        let prototype_count = prototype_items.len() - usize::from(prototype_variadic.is_some());
        if prototype_count > child_count && child_variadic.is_none() {
            return InheritanceStatus::Incompatible;
        }
        let mut is_unknown = false;
        let checked_count = child_items.len().max(prototype_items.len());
        for parameter_position in 0..checked_count {
            let prototype_parameter = if parameter_position < prototype_count {
                Some(&prototype_items[parameter_position])
            } else {
                prototype_variadic
            };
            let child_parameter = if parameter_position < child_count {
                Some(&child_items[parameter_position])
            } else {
                child_variadic
            };
            let (Some(prototype_parameter), Some(child_parameter)) =
                (prototype_parameter, child_parameter)
            else {
                continue;
            };
            if prototype_parameter.is_by_reference != child_parameter.is_by_reference {
                return InheritanceStatus::Incompatible;
            }
            match (
                &child_parameter.parameter_type,
                &prototype_parameter.parameter_type,
            ) {
                (None, _) => {}
                (Some(child_type), None) => {
                    if !is_mixed(child_type) {
                        return InheritanceStatus::Incompatible;
                    }
                }
                // Contravariance: the child accepts what the parent does.
                (Some(child_type), Some(prototype_type)) => {
                    match self.check_subtype(
                        prototype_type,
                        self.prototype_class,
                        child_type,
                        self.child_class,
                    ) {
                        Some(false) => return InheritanceStatus::Incompatible,
                        None => is_unknown = true,
                        Some(true) => {}
                    }
                }
            }
        }
        let parameter_status = if is_unknown {
            InheritanceStatus::Unresolved
        } else {
            InheritanceStatus::Compatible
        };
        let Some(prototype_return) = &prototype_function.return_type else {
            return parameter_status;
        };
        let return_mismatch = if prototype_function.has_tentative_return_type {
            InheritanceStatus::TentativeMismatch
        } else {
            InheritanceStatus::Incompatible
        };
        // Removing a return type is allowed only from a tentative one,
        // with the deprecation.
        let Some(child_return) = &child_function.return_type else {
            return match (return_mismatch, parameter_status) {
                (InheritanceStatus::TentativeMismatch, InheritanceStatus::Compatible) => {
                    InheritanceStatus::TentativeMismatch
                }
                (InheritanceStatus::TentativeMismatch, _) => parameter_status,
                _ => InheritanceStatus::Incompatible,
            };
        };
        // Covariance: the child returns what the parent promises.
        match self.check_subtype(
            child_return,
            self.child_class,
            prototype_return,
            self.prototype_class,
        ) {
            Some(false) => return_mismatch,
            None => InheritanceStatus::Unresolved,
            Some(true) => parameter_status,
        }
    }

    /// Whether every value of `sub_type` is a value of `super_type`
    /// (`None` when it depends on a class that isn't declared).
    fn check_subtype(
        &self,
        sub_type: &TypeDecl,
        sub_scope: &RuntimeClass,
        super_type: &TypeDecl,
        super_scope: &RuntimeClass,
    ) -> Option<bool> {
        // `never` fits anything; `void` only `void`.
        if sub_type.type_mask & TypeDecl::NEVER_MASK != 0 {
            return Some(true);
        }
        if (sub_type.type_mask & TypeDecl::VOID_MASK != 0)
            != (super_type.type_mask & TypeDecl::VOID_MASK != 0)
        {
            return Some(false);
        }
        if is_mixed(super_type) {
            return Some(true);
        }
        if is_mixed(sub_type) {
            return Some(false);
        }
        let super_mask = super_type.type_mask;
        for type_bit in [
            TypeDecl::NULL_MASK,
            TypeDecl::FALSE_MASK,
            TypeDecl::TRUE_MASK,
            TypeDecl::INT_MASK,
            TypeDecl::FLOAT_MASK,
            TypeDecl::STRING_MASK,
            TypeDecl::ARRAY_MASK,
            TypeDecl::OBJECT_MASK,
            TypeDecl::CALLABLE_MASK,
            TypeDecl::VOID_MASK,
        ] {
            if sub_type.type_mask & type_bit != 0 && super_mask & type_bit == 0 {
                return Some(false);
            }
        }
        if sub_type.type_mask & TypeDecl::STATIC_MASK != 0
            && super_mask & (TypeDecl::STATIC_MASK | TypeDecl::OBJECT_MASK) == 0
        {
            // `static` is a subtype of the class it is used in.
            let static_covered = super_type.class_items.iter().any(|class_item| {
                matches!(class_item, ClassTypeItem::Named(class_name)
                    if self.resolve_class(class_name, super_scope)
                        .is_some_and(|super_class| sub_scope.is_subclass_of_ref(&super_class)))
            });
            if !static_covered {
                return Some(false);
            }
        }
        let mut is_unknown = false;
        for sub_item in &sub_type.class_items {
            let member_items: Vec<&[u8]> = match sub_item {
                ClassTypeItem::Named(class_name) => vec![class_name],
                ClassTypeItem::Intersection(name_items) => name_items
                    .iter()
                    .map(|class_name| &class_name[..])
                    .collect(),
            };
            let is_intersection = matches!(sub_item, ClassTypeItem::Intersection(_));
            if super_mask & TypeDecl::OBJECT_MASK != 0 {
                continue;
            }
            if let ClassTypeItem::Named(class_name) = sub_item {
                // `Closure` is callable; in a final class, `self` is
                // `static`.
                if super_mask & TypeDecl::CALLABLE_MASK != 0
                    && class_name.eq_ignore_ascii_case(b"Closure")
                {
                    continue;
                }
                let names_scope = &class_name[..] == b"self"
                    || class_name.to_ascii_lowercase() == sub_scope.lower_name;
                if super_mask & TypeDecl::STATIC_MASK != 0 && names_scope && sub_scope.is_final {
                    continue;
                }
            }
            // A class name is covered by a class it extends, or by an
            // intersection it fits entirely.
            let mut item_result = Some(false);
            for super_item in &super_type.class_items {
                let super_members: Vec<&[u8]> = match super_item {
                    ClassTypeItem::Named(class_name) => vec![class_name],
                    ClassTypeItem::Intersection(name_items) => name_items
                        .iter()
                        .map(|class_name| &class_name[..])
                        .collect(),
                };
                let mut covers_all = Some(true);
                for super_member in &super_members {
                    let mut member_covered = Some(false);
                    for sub_member in &member_items {
                        match self.check_class_subtype(
                            sub_member,
                            sub_scope,
                            super_member,
                            super_scope,
                        ) {
                            Some(true) => {
                                member_covered = Some(true);
                                break;
                            }
                            None => member_covered = None,
                            Some(false) => {}
                        }
                        if !is_intersection {
                            break;
                        }
                    }
                    covers_all = match (covers_all, member_covered) {
                        (Some(false), _) | (_, Some(false)) => Some(false),
                        (None, _) | (_, None) => None,
                        _ => Some(true),
                    };
                }
                match covers_all {
                    Some(true) => {
                        item_result = Some(true);
                        break;
                    }
                    None => item_result = None,
                    Some(false) => {}
                }
            }
            match item_result {
                Some(false) => return Some(false),
                None => is_unknown = true,
                Some(true) => {}
            }
        }
        if is_unknown { None } else { Some(true) }
    }

    /// Whether the class `sub_name` extends or implements `super_name`.
    fn check_class_subtype(
        &self,
        sub_name: &[u8],
        sub_scope: &RuntimeClass,
        super_name: &[u8],
        super_scope: &RuntimeClass,
    ) -> Option<bool> {
        let sub_class = self.resolve_class(sub_name, sub_scope);
        let super_class = self.resolve_class(super_name, super_scope);
        match (sub_class, super_class) {
            (Some(sub_class), Some(super_class)) => Some(sub_class.is_subclass_of(&super_class)),
            _ => {
                let resolve_text = |class_name: &[u8], scope_class: &RuntimeClass| match class_name
                {
                    b"self" => scope_class.lower_name.clone(),
                    other_name => other_name.to_ascii_lowercase(),
                };
                if resolve_text(sub_name, sub_scope) == resolve_text(super_name, super_scope) {
                    Some(true)
                } else {
                    None
                }
            }
        }
    }

    /// A class named in a type, with `self` and `parent` resolved; the
    /// class being linked counts as declared.
    fn resolve_class(
        &self,
        class_name: &[u8],
        scope_class: &RuntimeClass,
    ) -> Option<RuntimeClassRef> {
        let resolved_name: Vec<u8> = match class_name {
            b"self" => scope_class.lower_name.clone(),
            b"parent" => scope_class.parent_class.as_ref()?.lower_name.clone(),
            other_name => other_name.to_ascii_lowercase(),
        };
        if resolved_name == self.child_class.lower_name {
            return Some(RuntimeClassRef::Linking(
                self.child_class.ancestor_name_set.clone(),
                self.child_class.lower_name.clone(),
            ));
        }
        self.runner
            .find_class(&resolved_name)
            .map(RuntimeClassRef::Declared)
    }
}

/// A class in a type check: a declared one, or the one being linked (not
/// registered yet), by its ancestors.
enum RuntimeClassRef {
    Declared(Rc<RuntimeClass>),
    Linking(std::collections::HashSet<Vec<u8>>, Vec<u8>),
}

impl RuntimeClassRef {
    fn is_subclass_of(&self, super_class: &RuntimeClassRef) -> bool {
        let super_name = match super_class {
            RuntimeClassRef::Declared(super_class) => &super_class.lower_name,
            RuntimeClassRef::Linking(_, lower_name) => lower_name,
        };
        match self {
            RuntimeClassRef::Declared(sub_class) => {
                sub_class.ancestor_name_set.contains(super_name)
            }
            RuntimeClassRef::Linking(ancestor_set, _) => ancestor_set.contains(super_name),
        }
    }
}

impl RuntimeClass {
    fn is_subclass_of_ref(&self, super_class: &RuntimeClassRef) -> bool {
        let super_name = match super_class {
            RuntimeClassRef::Declared(super_class) => &super_class.lower_name,
            RuntimeClassRef::Linking(_, lower_name) => lower_name,
        };
        self.ancestor_name_set.contains(super_name)
    }
}

fn is_mixed(type_decl: &TypeDecl) -> bool {
    type_decl.type_mask == TypeDecl::MIXED_MASK && type_decl.class_items.is_empty()
}

/// A method's declaration as PHP writes it in messages:
/// `A::f(int $a, &$b = 1, ...$rest): string`.
fn format_declaration(
    class_text: &str,
    method_text: &str,
    compiled_function: &CompiledFunction,
    scope_class: &RuntimeClass,
) -> String {
    let format_type = |type_decl: &TypeDecl| {
        type_decl.format_type(&|class_name| match class_name {
            b"self" => scope_class.get_name_text(),
            b"parent" => scope_class
                .parent_class
                .as_ref()
                .map(|parent_class| parent_class.get_name_text())
                .unwrap_or_else(|| "parent".to_string()),
            _ => get_display_class_name(&nphp_runtime::PhpString::from(class_name)),
        })
    };
    let parameter_texts: Vec<String> = compiled_function
        .parameter_items
        .iter()
        .map(|parameter_info| {
            let mut parameter_text = String::new();
            if let Some(parameter_type) = &parameter_info.parameter_type {
                parameter_text.push_str(&format_type(parameter_type));
                parameter_text.push(' ');
            }
            if parameter_info.is_by_reference {
                parameter_text.push('&');
            }
            if parameter_info.is_variadic {
                parameter_text.push_str("...");
            }
            parameter_text.push('$');
            parameter_text.push_str(&String::from_utf8_lossy(&parameter_info.parameter_name));
            if let Some(default_text) = &parameter_info.default_text {
                parameter_text.push_str(" = ");
                parameter_text.push_str(default_text);
            }
            parameter_text
        })
        .collect();
    let mut declaration_text = format!(
        "{class_text}::{method_text}({})",
        parameter_texts.join(", ")
    );
    if let Some(return_type) = &compiled_function.return_type {
        declaration_text.push_str(": ");
        declaration_text.push_str(&format_type(return_type));
    }
    declaration_text
}
