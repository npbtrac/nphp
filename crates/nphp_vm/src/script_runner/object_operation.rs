//! Objects and classes in the VM: declaring classes, `new`, method calls,
//! properties (with PHP's visibility rules and magic methods), class
//! constants, static properties, `clone`, `instanceof`, destructors and
//! `__toString`.
//!
//! Magic methods, destructors and `__toString` are PHP code that runs in
//! the middle of an instruction. [`ScriptRunner::run_nested_call`] runs
//! such a call to completion: it parks the current frame on the stack,
//! pushes the callee marked as a *call boundary*, and runs the frame loop
//! until the callee returns.

use std::rc::Rc;
use std::sync::Arc;

use nphp_compiler::bytecode::{
    ClassFlavor, ClassReference, CompiledFunction, CompiledScript, ElementPath, EnumBacking,
    FetchMode, Instruction, MemberNameOperand, MemberVisibility, PathRoot,
};
use nphp_runtime::php_object::{
    find_live_object, get_object_id_limit, take_pending_destructor_items,
};
use nphp_runtime::value_conversion::convert_to_bool;
use nphp_runtime::{
    ArrayKey, DiagnosticLevel, ObjectHandle, PhpArray, PhpReference, PhpString, PhpValue,
    RuntimeDiagnostic,
};

use super::class_registry::{
    CaseTableState, ClassLinkInput, ConstantState, RuntimeClass, RuntimeMethod, RuntimeProperty,
    RuntimeStaticProperty, add_builtin_method, create_builtin_class, get_display_class_name,
    get_visibility_word, link_class,
};
use super::{
    CallFrame, CallStart, CallTarget, FunctionHandle, InstructionFlow, MethodContext,
    ObjectPathMode, PendingCall, RaisedError, RunStop, ScriptRunner, TraceEntry,
    read_constant_name, read_operand_quietly,
};
use crate::builtin_registry::BuiltinFunction;
use crate::element_access::{ElementAction, PathKey, PathOutcome, modify_path, unset_path};
use crate::value_operation::{ThrownError, convert_operand_to_string};
use nphp_runtime::numeric_string::{NumericValue, parse_numeric_string};

/// Which magic method a guard protects (php-src's property guards): while
/// `__get('x')` runs for an object, reading `$this->x` inside it doesn't
/// call `__get` again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum MagicGuardKind {
    Get,
    Set,
    Isset,
    Unset,
}

/// Where a property access lands.
enum PropertySlot {
    /// A declared property the caller can see.
    Declared(Rc<RuntimeProperty>),
    /// Not declared (or a parent's private property): a dynamic property.
    Dynamic,
    /// A static property used as `$o->p`: a dynamic property, with a
    /// notice.
    StaticAsDynamic,
    /// Declared, but private or protected for the caller.
    Inaccessible(MemberVisibility),
}

/// The root of an element path, resolved.
pub(super) enum ResolvedRoot {
    Variable(u32),
    /// An object's property, present in its table under this key.
    Table(ObjectHandle, PhpString),
    StaticProperty(Rc<RuntimeStaticProperty>),
    /// A copy of a magic property (`__get`): changes to it are lost.
    Detached(PhpValue),
    /// A magic property changed as a whole (`$o->magic .= 'x'`): read with
    /// `__get` and written back with `__set`.
    Magic(ObjectHandle, PhpString),
    /// Nothing to work on (unsetting inside a missing property).
    Missing,
}

/// What a path root is resolved for; it decides PHP's error wording and
/// whether a missing property is created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RootPurpose {
    /// `$o->p[...] = v`, `$r = &$o->p`.
    Modify,
    /// `$o->p = &$r`: the property may be uninitialized.
    BindReference,
    /// `$o->p .= v`, `$o->p[...] .= v`.
    AssignOperation,
    /// `$o->p++`.
    Increment,
    /// `unset($o->p[...])`.
    Unset,
}

impl ScriptRunner<'_> {
    /// The instructions that work with classes and objects.
    pub(super) fn run_object_instruction(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        instruction: &Instruction,
        line_number: u32,
    ) -> Result<InstructionFlow, RaisedError> {
        match instruction {
            Instruction::DeclareClass { class_index } => {
                let compiled_script = current_frame.function_handle.compiled_script.clone();
                let unit_path = current_frame.function_handle.unit_path.clone();
                self.declare_class(
                    &compiled_script,
                    *class_index,
                    &unit_path,
                    Some(current_frame),
                )?;
            }
            Instruction::NewObject {
                class_reference,
                result_slot,
            } => {
                let runtime_class = self.resolve_class_reference(
                    compiled_function,
                    current_frame,
                    class_reference,
                )?;
                let object_handle =
                    self.instantiate_class(current_frame, &runtime_class, line_number)?;
                if let Some(native_payload) = object_handle.get_native_payload()
                    && let Some(construct_error) = native_payload.describe_construct_error()
                {
                    return Err(ThrownError::create_error(
                        native_payload.get_construct_error_class(),
                        construct_error,
                    )
                    .into());
                }
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Object(object_handle.clone());
                // The pending call pushed below is the constructor's.
                current_frame
                    .constructing_slot_items
                    .push((*result_slot, current_frame.pending_call_items.len() + 1));
                let Some(constructor_method) =
                    runtime_class.magic_method_set.constructor_method.clone()
                else {
                    // Only the result holds the object (php-src's `NEW`
                    // without a constructor call).
                    object_handle.drop_engine_copy();
                    current_frame.push_pending_call(PendingCall {
                        call_target: CallTarget::Discard,
                        display_name: PhpString::default(),
                        positional_items: Vec::new(),
                        named_items: Vec::new(),
                        method_context: None,
                        magic_name: None,
                        captured_items: Vec::new(),
                        function_label: None,
                    });
                    return Ok(InstructionFlow::Next);
                };
                if !self.is_method_visible(&constructor_method, current_frame.scope_class.as_ref())
                {
                    current_frame.constructing_slot_items.pop();
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Call to {} {}::{}() from {}",
                            get_visibility_word(constructor_method.visibility),
                            constructor_method
                                .declaring_class_name
                                .convert_to_lossy_text(),
                            constructor_method.method_name.convert_to_lossy_text(),
                            describe_scope(current_frame.scope_class.as_ref())
                        ),
                    )
                    .into());
                }
                let pending_call = self.make_method_call(
                    &constructor_method,
                    Some(object_handle),
                    runtime_class,
                    Vec::new(),
                );
                current_frame.push_pending_call(pending_call);
            }
            Instruction::FetchThis { result_slot } => {
                let Some(this_object) = &current_frame.this_object else {
                    return Err(ThrownError::create_error(
                        "Error",
                        "Using $this when not in object context",
                    )
                    .into());
                };
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Object(this_object.clone());
            }
            Instruction::InitMethodCall {
                object_operand,
                method_name,
            } => {
                let object_value =
                    self.take_operand(compiled_function, current_frame, *object_operand);
                let method_name =
                    self.read_method_name(compiled_function, current_frame, *method_name)?;
                let PhpValue::Object(object_handle) = object_value.resolve_reference() else {
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Call to a member function {}() on {}",
                            method_name.convert_to_lossy_text(),
                            describe_value_type(&object_value)
                        ),
                    )
                    .into());
                };
                let pending_call =
                    self.find_instance_method_call(current_frame, object_handle, &method_name)?;
                current_frame.push_pending_call(pending_call);
            }
            Instruction::InitStaticCall {
                class_reference,
                method_name,
            } => {
                let runtime_class = self.resolve_class_reference(
                    compiled_function,
                    current_frame,
                    class_reference,
                )?;
                let method_name =
                    self.read_method_name(compiled_function, current_frame, *method_name)?;
                let is_forwarding = matches!(
                    class_reference,
                    ClassReference::SelfClass
                        | ClassReference::ParentClass
                        | ClassReference::StaticClass
                );
                let pending_call = self.find_static_method_call(
                    current_frame,
                    runtime_class,
                    &method_name,
                    is_forwarding,
                )?;
                current_frame.push_pending_call(pending_call);
            }
            Instruction::FetchProperty {
                object_operand,
                property_name,
                fetch_mode,
                result_slot,
            } => {
                let object_value = match fetch_mode {
                    FetchMode::Read | FetchMode::Destructure => {
                        self.read_operand(compiled_function, current_frame, *object_operand)
                    }
                    FetchMode::Quiet
                    | FetchMode::Write
                    | FetchMode::IssetCheck
                    | FetchMode::EmptyCheck => read_operand_quietly(current_frame, *object_operand),
                };
                let property_name =
                    self.read_member_name(compiled_function, current_frame, *property_name)?;
                let property_value = self.read_object_property(
                    current_frame,
                    &object_value,
                    &property_name,
                    *fetch_mode,
                    line_number,
                )?;
                // php-src reads the object in place.
                object_value.drop_engine_copy();
                current_frame.temporary_slot_items[*result_slot as usize] = property_value;
            }
            Instruction::IssetProperty {
                object_operand,
                property_name,
                result_slot,
            } => {
                let object_value = read_operand_quietly(current_frame, *object_operand);
                let property_name =
                    self.read_member_name(compiled_function, current_frame, *property_name)?;
                let is_set = self.isset_object_property(
                    current_frame,
                    &object_value,
                    &property_name,
                    line_number,
                )?;
                object_value.drop_engine_copy();
                current_frame.temporary_slot_items[*result_slot as usize] = PhpValue::Bool(is_set);
            }
            Instruction::FetchStaticProperty {
                class_reference,
                property_name_index,
                fetch_mode,
                result_slot,
            } => {
                let property_name = read_constant_name(compiled_function, *property_name_index);
                let property_value = self.read_static_property_value(
                    compiled_function,
                    current_frame,
                    class_reference,
                    property_name,
                    *fetch_mode,
                    line_number,
                )?;
                current_frame.temporary_slot_items[*result_slot as usize] = property_value;
            }
            Instruction::FetchDynamicStaticProperty {
                class_reference,
                name_operand,
                fetch_mode,
                result_slot,
            } => {
                // As ZEND_FETCH_STATIC_PROP_R: the name is converted to a
                // string first (a class name in the operand comes after).
                let name_value = self.read_operand(compiled_function, current_frame, *name_operand);
                let property_name =
                    self.convert_value_to_text(current_frame, &name_value, line_number)?;
                let property_value = self.read_static_property_value(
                    compiled_function,
                    current_frame,
                    class_reference,
                    property_name.get_byte_slice(),
                    *fetch_mode,
                    line_number,
                )?;
                current_frame.temporary_slot_items[*result_slot as usize] = property_value;
            }
            Instruction::FetchClassConstant {
                class_reference,
                constant_name_index,
                result_slot,
            } => {
                let runtime_class = self.resolve_class_reference(
                    compiled_function,
                    current_frame,
                    class_reference,
                )?;
                let constant_name = read_constant_name(compiled_function, *constant_name_index);
                let reference_text = match class_reference {
                    ClassReference::SelfClass => "self".to_string(),
                    ClassReference::ParentClass => "parent".to_string(),
                    ClassReference::StaticClass => "static".to_string(),
                    _ => runtime_class.get_name_text(),
                };
                let constant_value = self.read_class_constant(
                    current_frame,
                    &runtime_class,
                    constant_name,
                    &reference_text,
                    line_number,
                )?;
                current_frame.temporary_slot_items[*result_slot as usize] = constant_value;
            }
            Instruction::FetchClassName {
                class_reference,
                result_slot,
            } => {
                let class_name = match class_reference {
                    ClassReference::Dynamic(value_operand) => {
                        let class_value =
                            self.read_operand(compiled_function, current_frame, *value_operand);
                        let PhpValue::Object(object_handle) = class_value.resolve_reference()
                        else {
                            return Err(ThrownError::create_error(
                                "TypeError",
                                format!(
                                    "Cannot use \"::class\" on {}",
                                    describe_value_type(&class_value)
                                ),
                            )
                            .into());
                        };
                        object_handle.get_class_name()
                    }
                    _ => self
                        .resolve_class_reference(compiled_function, current_frame, class_reference)?
                        .class_name
                        .clone(),
                };
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::String(class_name);
            }
            Instruction::InstanceOf {
                value_operand,
                class_reference,
                result_slot,
            } => {
                let tested_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                let target_class = match class_reference {
                    ClassReference::Named(name_index) => {
                        self.find_class(read_constant_name(compiled_function, *name_index))
                    }
                    ClassReference::Dynamic(class_operand) => {
                        match self.read_operand(compiled_function, current_frame, *class_operand) {
                            PhpValue::Object(object_handle) => {
                                Some(self.get_object_class(&object_handle))
                            }
                            PhpValue::String(class_name) => {
                                self.find_class(class_name.get_byte_slice())
                            }
                            _ => {
                                return Err(ThrownError::create_error(
                                    "Error",
                                    "Class name must be a valid object or a string",
                                )
                                .into());
                            }
                        }
                    }
                    _ => Some(self.resolve_class_reference(
                        compiled_function,
                        current_frame,
                        class_reference,
                    )?),
                };
                let is_instance = match (tested_value.resolve_reference(), target_class) {
                    (PhpValue::Object(object_handle), Some(target_class)) => self
                        .get_object_class(&object_handle)
                        .is_subclass_of(&target_class),
                    _ => false,
                };
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Bool(is_instance);
            }
            Instruction::CloneObject {
                value_operand,
                with_operand,
                result_slot,
            } => {
                let cloned_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                // PHP 8.5's `clone` is a function: a non-object is a
                // `TypeError`.
                let PhpValue::Object(object_handle) = cloned_value.resolve_reference() else {
                    return Err(ThrownError::create_error(
                        "TypeError",
                        format!(
                            "clone(): Argument #1 ($object) must be of type object, {} given",
                            describe_value_type(&cloned_value)
                        ),
                    )
                    .into());
                };
                let with_array = match with_operand {
                    Some(with_operand) => {
                        match self
                            .read_operand(compiled_function, current_frame, *with_operand)
                            .resolve_reference()
                        {
                            PhpValue::Array(with_array) => Some(with_array),
                            other_value => {
                                return Err(ThrownError::create_error(
                                    "TypeError",
                                    format!(
                                        "clone(): Argument #2 ($withProperties) must be of type array, {} given",
                                        describe_value_type(&other_value)
                                    ),
                                )
                                .into());
                            }
                        }
                    }
                    None => None,
                };
                let new_handle = self.clone_object(current_frame, &object_handle, line_number)?;
                // `clone($o, [...])`: the properties are set on the copy as
                // in `__clone`, so readonly ones may change once.
                if let Some(with_array) = with_array {
                    let object_id = new_handle.get_object_id();
                    self.cloning_object_set.insert(object_id);
                    let new_value = PhpValue::Object(new_handle.clone());
                    let mut write_result = Ok(());
                    for (array_key, element_value) in with_array.iterate_entry_items() {
                        let ArrayKey::String(property_name) = array_key else {
                            write_result = Err(ThrownError::create_error(
                                "Error",
                                "Cannot assign to an integer property in clone()",
                            )
                            .into());
                            break;
                        };
                        if let Err(raised_error) = self.write_object_property(
                            current_frame,
                            &new_value,
                            &property_name,
                            element_value.resolve_reference(),
                            line_number,
                        ) {
                            write_result = Err(raised_error);
                            break;
                        }
                    }
                    self.cloning_object_set.remove(&object_id);
                    write_result?;
                }
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Object(new_handle);
            }
            Instruction::InitParentHookCall {
                property_name_index,
                is_set,
            } => {
                let property_name = read_constant_name(compiled_function, *property_name_index);
                let property_text = String::from_utf8_lossy(property_name).into_owned();
                let scope_class = current_frame.scope_class.clone().ok_or_else(|| {
                    RaisedError::from(ThrownError::create_error(
                        "Error",
                        "Cannot access \"parent\" when no class scope is active",
                    ))
                })?;
                let parent_class = scope_class.parent_class.clone().ok_or_else(|| {
                    RaisedError::from(ThrownError::create_error(
                        "Error",
                        "Cannot use \"parent\" when current class scope has no parent",
                    ))
                })?;
                let Some(parent_property) = parent_class.property_map.get(property_name).cloned()
                else {
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Undefined property {}::${property_text}",
                            parent_class.get_name_text()
                        ),
                    )
                    .into());
                };
                let this_object = current_frame.this_object.clone();
                let hook_method = if *is_set {
                    &parent_property.set_hook
                } else {
                    &parent_property.get_hook
                };
                let pending_call = match hook_method {
                    Some(hook_method) => self.make_method_call(
                        hook_method,
                        this_object,
                        current_frame
                            .static_class
                            .clone()
                            .unwrap_or(scope_class.clone()),
                        Vec::new(),
                    ),
                    None => {
                        let table_key = scope_class
                            .property_map
                            .get(property_name)
                            .map_or(parent_property.table_key.clone(), |own_property| {
                                own_property.table_key.clone()
                            });
                        PendingCall {
                            call_target: CallTarget::StoredProperty {
                                table_key,
                                is_set: *is_set,
                            },
                            display_name: format!(
                                "{}::${property_text}::{}",
                                parent_class.get_name_text(),
                                if *is_set { "set" } else { "get" }
                            )
                            .into(),
                            positional_items: Vec::new(),
                            named_items: Vec::new(),
                            method_context: Some(MethodContext {
                                this_object,
                                scope_class: scope_class.clone(),
                                static_class: scope_class,
                                static_scope_id: u32::MAX,
                                hook_property_name: None,
                            }),
                            magic_name: None,
                            captured_items: Vec::new(),
                            function_label: None,
                        }
                    }
                };
                current_frame.push_pending_call(pending_call);
            }
            other_instruction => unreachable!("not an object instruction: {other_instruction:?}"),
        }
        Ok(InstructionFlow::Next)
    }

    /// Registers `stdClass`, the one class that exists before any is
    /// declared.
    pub(super) fn register_standard_class(&mut self) {
        // The attribute classes (`Attribute`, `Deprecated`, ...) come with
        // Core's stub.
        let builtin_items: [(&str, ClassFlavor, &[&str]); 2] = [
            ("stdClass", ClassFlavor::Class, &[]),
            ("Closure", ClassFlavor::Class, &[]),
        ];
        for (class_name, class_flavor, ancestor_name_items) in builtin_items {
            let class_id = self.class_items.len() as u32;
            let mut builtin_class =
                create_builtin_class(class_id, class_name, class_flavor, ancestor_name_items);
            if class_name == "Closure" {
                builtin_class.allows_dynamic_properties = false;
                for (method_name, builtin_function, is_static) in [
                    ("bind", BuiltinFunction::ClosureBind, true),
                    ("bindTo", BuiltinFunction::ClosureBindTo, false),
                    ("call", BuiltinFunction::ClosureCall, false),
                    ("fromCallable", BuiltinFunction::ClosureFromCallable, true),
                    ("__invoke", BuiltinFunction::ClosureInvoke, false),
                ] {
                    add_builtin_method(
                        &mut builtin_class,
                        method_name,
                        builtin_function,
                        is_static,
                        false,
                    );
                }
            }
            let builtin_class = Rc::new(builtin_class);
            self.class_map
                .insert(builtin_class.lower_name.clone(), class_id);
            self.exact_class_map
                .insert(builtin_class.class_name.get_byte_slice().to_vec(), class_id);
            self.class_items.push(builtin_class);
        }
        // The engine's interfaces (`Iterator`, `ArrayAccess`, `Stringable`,
        // `UnitEnum`, ...) come from their stub, with their methods.
        self.load_engine_interface_items();
        // `Generator` and `Fiber`.
        let iteration_items: [(&str, ClassFlavor, &[&str]); 2] = [
            (
                "Generator",
                ClassFlavor::Class,
                &["Iterator", "Traversable"],
            ),
            ("Fiber", ClassFlavor::Class, &[]),
        ];
        for (class_name, class_flavor, ancestor_name_items) in iteration_items {
            let class_id = self.class_items.len() as u32;
            let mut builtin_class =
                create_builtin_class(class_id, class_name, class_flavor, ancestor_name_items);
            builtin_class.is_final = matches!(class_name, "Generator" | "Fiber");
            if class_name == "Fiber" {
                for (method_name, builtin_function, is_static) in [
                    ("__construct", BuiltinFunction::FiberConstruct, false),
                    ("start", BuiltinFunction::FiberStart, false),
                    ("resume", BuiltinFunction::FiberResume, false),
                    ("throw", BuiltinFunction::FiberThrow, false),
                    ("getReturn", BuiltinFunction::FiberGetReturn, false),
                    ("isStarted", BuiltinFunction::FiberIsStarted, false),
                    ("isSuspended", BuiltinFunction::FiberIsSuspended, false),
                    ("isRunning", BuiltinFunction::FiberIsRunning, false),
                    ("isTerminated", BuiltinFunction::FiberIsTerminated, false),
                    ("suspend", BuiltinFunction::FiberSuspend, true),
                    ("getCurrent", BuiltinFunction::FiberGetCurrent, true),
                ] {
                    add_builtin_method(
                        &mut builtin_class,
                        method_name,
                        builtin_function,
                        is_static,
                        true,
                    );
                }
                builtin_class.magic_method_set.constructor_method =
                    builtin_class.method_map.get(&b"__construct"[..]).cloned();
            }
            builtin_class.allows_dynamic_properties = false;
            if class_name == "Generator" {
                for (method_name, builtin_function) in [
                    ("current", BuiltinFunction::GeneratorCurrent),
                    ("key", BuiltinFunction::GeneratorKey),
                    ("next", BuiltinFunction::GeneratorNext),
                    ("valid", BuiltinFunction::GeneratorValid),
                    ("rewind", BuiltinFunction::GeneratorRewind),
                    ("send", BuiltinFunction::GeneratorSend),
                    ("throw", BuiltinFunction::GeneratorThrow),
                    ("getReturn", BuiltinFunction::GeneratorGetReturn),
                ] {
                    add_builtin_method(
                        &mut builtin_class,
                        method_name,
                        builtin_function,
                        false,
                        true,
                    );
                }
            }
            let builtin_class = Rc::new(builtin_class);
            self.class_map
                .insert(builtin_class.lower_name.clone(), class_id);
            self.exact_class_map
                .insert(builtin_class.class_name.get_byte_slice().to_vec(), class_id);
            self.class_items.push(builtin_class);
        }
    }

    /// Declares the classes of a unit that PHP binds before the unit runs:
    /// top-level classes without interfaces whose parent exists now.
    pub(super) fn declare_early_class_items(
        &mut self,
        compiled_script: &Arc<CompiledScript>,
        unit_path: &Rc<str>,
    ) -> Result<(), RaisedError> {
        for class_index in &compiled_script.early_class_items {
            let compiled_class = &compiled_script.class_items[*class_index as usize];
            if let Some(parent_name) = &compiled_class.parent_name
                && self.find_class(parent_name).is_none()
            {
                continue;
            }
            // A name already in use is reported when the statement runs.
            if self.find_class(&compiled_class.class_name).is_some() {
                continue;
            }
            self.declare_class(compiled_script, *class_index, unit_path, None)?;
        }
        Ok(())
    }

    /// Declares a class: finds its parent and interfaces, links it and
    /// registers it. A class declared early isn't declared again when its
    /// statement runs.
    pub(super) fn declare_class(
        &mut self,
        compiled_script: &Arc<CompiledScript>,
        class_index: u32,
        unit_path: &Rc<str>,
        mut current_frame: Option<&mut CallFrame>,
    ) -> Result<u32, RaisedError> {
        let source_key = (Arc::as_ptr(compiled_script) as usize, class_index);
        if let Some(class_id) = self.source_class_map.get(&source_key) {
            return Ok(*class_id);
        }
        let mut compiled_class = &compiled_script.class_items[class_index as usize];
        // An anonymous class's name ends with where it was declared:
        // `class@anonymous\0/path/file.php:3$0`.
        let anonymous_class;
        if compiled_class.is_anonymous {
            let mut full_name = compiled_class.class_name.to_vec();
            full_name.push(0);
            full_name.extend_from_slice(
                format!(
                    "{unit_path}:{}${:x}",
                    compiled_class.declared_line, self.anonymous_class_count
                )
                .as_bytes(),
            );
            self.anonymous_class_count += 1;
            anonymous_class = nphp_compiler::bytecode::CompiledClass {
                class_name: full_name.into(),
                ..compiled_class.clone()
            };
            compiled_class = &anonymous_class;
        }
        let class_line = compiled_class.declared_line;
        let make_fatal = |runner: &Self,
                          trace_frame: Option<&CallFrame>,
                          error_message: String,
                          line_number: u32| {
            let trace_text = match trace_frame {
                Some(current_frame) => runner.format_trace_text(None, current_frame),
                None => "#0 {main}".to_string(),
            };
            RaisedError::from_stop(RunStop::Fatal(
                error_message,
                line_number,
                trace_text,
                unit_path.clone(),
            ))
        };
        let lower_name = compiled_class.class_name.to_ascii_lowercase();
        let class_text = String::from_utf8_lossy(&compiled_class.class_name).into_owned();
        if let Some(existing_id) = self.class_map.get(&lower_name) {
            let existing_class = self.class_items[*existing_id as usize].clone();
            if existing_class.source_key == source_key {
                return Ok(existing_class.class_id);
            }
            let existing_kind = get_flavor_word(existing_class.class_flavor);
            let existing_text = existing_class.get_name_text();
            let error_message = if existing_class.declared_line == 0 {
                format!("Cannot redeclare {existing_kind} {existing_text}")
            } else {
                format!(
                    "Cannot redeclare {existing_kind} {existing_text} (previously declared in {}:{})",
                    existing_class.declared_path, existing_class.declared_line
                )
            };
            return Err(make_fatal(
                self,
                current_frame.as_deref(),
                error_message,
                class_line,
            ));
        }
        let parent_class = match &compiled_class.parent_name {
            None => None,
            Some(parent_name) => {
                let Some(parent_class) =
                    self.find_or_autoload_class(current_frame.as_deref_mut(), parent_name)?
                else {
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Class \"{}\" not found",
                            String::from_utf8_lossy(parent_name)
                        ),
                    )
                    .into());
                };
                if parent_class.class_flavor != ClassFlavor::Class {
                    return Err(make_fatal(
                        self,
                        current_frame.as_deref(),
                        format!(
                            "Class {class_text} cannot extend {} {}",
                            get_flavor_word(parent_class.class_flavor),
                            parent_class.get_name_text()
                        ),
                        class_line,
                    ));
                }
                if parent_class.is_final {
                    return Err(make_fatal(
                        self,
                        current_frame.as_deref(),
                        format!(
                            "Class {class_text} cannot extend final class {}",
                            parent_class.get_name_text()
                        ),
                        class_line,
                    ));
                }
                Some(parent_class)
            }
        };
        let mut interface_items = Vec::new();
        for interface_name in &compiled_class.interface_name_items {
            let Some(interface_class) =
                self.find_or_autoload_class(current_frame.as_deref_mut(), interface_name)?
            else {
                return Err(ThrownError::create_error(
                    "Error",
                    format!(
                        "Interface \"{}\" not found",
                        String::from_utf8_lossy(interface_name)
                    ),
                )
                .into());
            };
            if interface_class.class_flavor != ClassFlavor::Interface {
                return Err(make_fatal(
                    self,
                    current_frame.as_deref(),
                    format!(
                        "{class_text} cannot implement {} - it is not an interface",
                        interface_class.get_name_text()
                    ),
                    class_line,
                ));
            }
            interface_items.push(interface_class);
        }
        if compiled_class.class_flavor == ClassFlavor::Enum {
            let mut enum_interface_items = vec![self.find_class(b"UnitEnum").expect("built in")];
            if compiled_class.enum_backing.is_some() {
                enum_interface_items.push(self.find_class(b"BackedEnum").expect("built in"));
            }
            enum_interface_items.extend(interface_items);
            interface_items = enum_interface_items;
        }
        let mut trait_items = Vec::new();
        for trait_name in compiled_class
            .trait_use_items
            .iter()
            .flat_map(|trait_use_info| trait_use_info.trait_name_items.iter())
        {
            let Some(trait_class) =
                self.find_or_autoload_class(current_frame.as_deref_mut(), trait_name)?
            else {
                return Err(ThrownError::create_error(
                    "Error",
                    format!(
                        "Trait \"{}\" not found",
                        String::from_utf8_lossy(trait_name)
                    ),
                )
                .into());
            };
            if trait_class.class_flavor != ClassFlavor::Trait {
                return Err(ThrownError::create_error(
                    "Error",
                    format!(
                        "{class_text} cannot use {} - it is not a trait",
                        trait_class.get_name_text()
                    ),
                )
                .into());
            }
            trait_items.push(trait_class);
        }
        let class_id = self.class_items.len() as u32;
        // One unit handle for every method of the class.
        let unit_function_handle =
            FunctionHandle::create_handle(compiled_script.clone(), None, unit_path.clone());
        let make_function_handle =
            |function_index: u32| unit_function_handle.create_sibling(Some(function_index));
        let checked_trait_items = trait_items.clone();
        let runtime_class = link_class(ClassLinkInput {
            class_id,
            compiled_class,
            make_function_handle: &make_function_handle,
            source_key,
            declared_path: unit_path.clone(),
            parent_class,
            interface_items,
            trait_items,
            find_class_name: &|class_name: &[u8]| {
                self.find_class(class_name)
                    .map(|found_class| (found_class.get_name_text(), found_class.class_flavor))
            },
        })
        .map_err(|link_failure| {
            make_fatal(
                self,
                current_frame.as_deref(),
                link_failure.error_message,
                link_failure.line_number,
            )
        })?;
        let mut deprecation_items =
            match self.check_method_signatures(&runtime_class, &checked_trait_items) {
                Ok(deprecation_items) => deprecation_items,
                Err((error_message, error_line)) => {
                    return Err(make_fatal(
                        self,
                        current_frame.as_deref(),
                        error_message,
                        error_line,
                    ));
                }
            };
        // php-src's `zend_implement_serializable()`: a class (an
        // inheriting one too) using `Serializable` without the newer
        // methods.
        if matches!(
            runtime_class.class_flavor,
            ClassFlavor::Class | ClassFlavor::Enum
        ) && !compiled_class.is_abstract
            && !self.is_internal_class(&runtime_class)
            && runtime_class
                .ancestor_name_set
                .contains(&b"serializable"[..])
            && (!runtime_class.method_map.contains_key(&b"__serialize"[..])
                || !runtime_class.method_map.contains_key(&b"__unserialize"[..]))
        {
            deprecation_items.push((
                format!(
                    "{} implements the Serializable interface, which is deprecated. Implement __serialize() and __unserialize() instead (or in addition, if support for old PHP versions is necessary)",
                    runtime_class.get_name_text()
                ),
                class_line,
            ));
        }
        let is_serializable_enum = runtime_class.class_flavor == ClassFlavor::Enum
            && runtime_class
                .ancestor_name_set
                .contains(&b"serializable"[..]);
        let class_text = runtime_class.get_name_text();
        if !is_serializable_enum {
            self.class_map.insert(lower_name, class_id);
            self.exact_class_map
                .insert(compiled_class.class_name.to_vec(), class_id);
            self.source_class_map.insert(source_key, class_id);
            self.class_items.push(Rc::new(runtime_class));
        }
        // The class stays declared when an error handler throws for one
        // of these, as in PHP.
        for (deprecation_message, deprecation_line) in deprecation_items {
            self.report_runtime_error(
                crate::error_output::E_DEPRECATED,
                &deprecation_message,
                deprecation_line,
                current_frame.as_deref_mut(),
            )?;
        }
        if is_serializable_enum {
            return Err(make_fatal(
                self,
                current_frame.as_deref(),
                format!("Enum {class_text} cannot implement the Serializable interface"),
                class_line,
            ));
        }
        Ok(class_id)
    }

    /// A class by name (case-insensitive, an optional leading `\`).
    pub(super) fn find_class(&self, class_name: &[u8]) -> Option<Rc<RuntimeClass>> {
        let class_name = class_name.strip_prefix(b"\\").unwrap_or(class_name);
        let class_id = match self.exact_class_map.get(class_name) {
            Some(class_id) => *class_id,
            None => *self.class_map.get(&class_name.to_ascii_lowercase())?,
        };
        Some(self.class_items[class_id as usize].clone())
    }

    pub(super) fn get_object_class(&self, object_handle: &ObjectHandle) -> Rc<RuntimeClass> {
        let class_name = object_handle.borrow_class_name();
        // The class noted on the object the last time, when it is still
        // the object's class (an object never changes class).
        if let Some(runtime_class) = self
            .class_items
            .get(object_handle.read_class_slot() as usize)
            && runtime_class.class_name.get_byte_slice() == class_name.get_byte_slice()
        {
            return runtime_class.clone();
        }
        let class_id = *self
            .exact_class_map
            .get(class_name.get_byte_slice())
            .expect("an object's class is declared");
        object_handle.note_class_slot(class_id);
        self.class_items[class_id as usize].clone()
    }

    /// The class a `ClassReference` means where the code runs now.
    pub(super) fn resolve_class_reference(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        class_reference: &ClassReference,
    ) -> Result<Rc<RuntimeClass>, RaisedError> {
        let make_error = |error_message: String| -> RaisedError {
            ThrownError::create_error("Error", error_message).into()
        };
        match class_reference {
            ClassReference::Named(name_index) => {
                let class_name = read_constant_name(compiled_function, *name_index);
                self.find_or_autoload_class(Some(current_frame), class_name)?
                    .ok_or_else(|| {
                        make_error(format!(
                            "Class \"{}\" not found",
                            String::from_utf8_lossy(class_name)
                        ))
                    })
            }
            ClassReference::SelfClass => current_frame.scope_class.clone().ok_or_else(|| {
                make_error("Cannot access \"self\" when no class scope is active".to_string())
            }),
            ClassReference::ParentClass => {
                let scope_class = current_frame.scope_class.clone().ok_or_else(|| {
                    make_error("Cannot access \"parent\" when no class scope is active".to_string())
                })?;
                scope_class.parent_class.clone().ok_or_else(|| {
                    make_error(
                        "Cannot use \"parent\" when current class scope has no parent".to_string(),
                    )
                })
            }
            ClassReference::StaticClass => current_frame.static_class.clone().ok_or_else(|| {
                make_error("Cannot access \"static\" when no class scope is active".to_string())
            }),
            ClassReference::Anonymous(class_index) => {
                let compiled_script = current_frame.function_handle.compiled_script.clone();
                let unit_path = current_frame.function_handle.unit_path.clone();
                let class_id = self.declare_class(
                    &compiled_script,
                    *class_index,
                    &unit_path,
                    Some(current_frame),
                )?;
                Ok(self.class_items[class_id as usize].clone())
            }
            ClassReference::Dynamic(class_operand) => {
                match self.read_operand(compiled_function, current_frame, *class_operand) {
                    PhpValue::Object(object_handle) => Ok(self.get_object_class(&object_handle)),
                    PhpValue::String(class_name) => self
                        .find_or_autoload_class(Some(current_frame), class_name.get_byte_slice())?
                        .ok_or_else(|| {
                            make_error(format!(
                                "Class \"{}\" not found",
                                class_name.convert_to_lossy_text()
                            ))
                        }),
                    _ => Err(make_error(
                        "Class name must be a valid object or a string".to_string(),
                    )),
                }
            }
        }
    }

    /// The value of a property for reading (`$o->p`, `$o->p ?? ...`).
    pub(super) fn read_object_property(
        &mut self,
        current_frame: &mut CallFrame,
        object_value: &PhpValue,
        property_name: &PhpString,
        fetch_mode: FetchMode,
        line_number: u32,
    ) -> Result<PhpValue, RaisedError> {
        let PhpValue::Object(object_handle) = object_value.resolve_reference() else {
            if matches!(fetch_mode, FetchMode::Read | FetchMode::Destructure) {
                self.diagnostic_items
                    .push(RuntimeDiagnostic::create_warning(format!(
                        "Attempt to read property \"{}\" on {}",
                        property_name.convert_to_lossy_text(),
                        describe_value_type(object_value)
                    )));
            }
            return Ok(PhpValue::Null);
        };
        // php-src works on the object in place.
        let object_handle = nphp_runtime::php_object::EngineObjectCopy::create_copy(object_handle);
        if let Some(property_handler) = nphp_ext_api::find_property_handler(&object_handle) {
            if fetch_mode == FetchMode::EmptyCheck {
                // `empty($o->p)`: the class's `has_property` answers; the
                // result only needs the right truthiness.
                if let Some(hook_result) =
                    self.run_property_hook(Some(current_frame), |native_context| {
                        (property_handler.has_property)(
                            native_context,
                            &object_handle,
                            property_name,
                            nphp_ext_api::PropertyCheckKind::NotEmpty,
                        )
                    })
                {
                    return Ok(if hook_result? {
                        PhpValue::Bool(true)
                    } else {
                        PhpValue::Null
                    });
                }
            } else {
                // `$o->p->q = v` and friends first ask for a pointer.
                if fetch_mode == FetchMode::Write
                    && let Some(fetch_pointer) = property_handler.fetch_property_pointer
                    && let Some(hook_result) =
                        self.run_property_hook(Some(current_frame), |native_context| {
                            fetch_pointer(native_context, &object_handle, property_name)
                        })
                {
                    return hook_result;
                }
                let property_reader = match fetch_mode {
                    FetchMode::Quiet | FetchMode::IssetCheck => property_handler
                        .read_quiet_property
                        .unwrap_or(property_handler.read_property),
                    _ => property_handler.read_property,
                };
                if let Some(hook_result) = self
                    .run_property_hook(Some(current_frame), |native_context| {
                        property_reader(native_context, &object_handle, property_name)
                    })
                {
                    return hook_result;
                }
            }
        }
        // `empty($o->p)` reads quietly unless a handler answered.
        let fetch_mode = if fetch_mode == FetchMode::EmptyCheck {
            FetchMode::Quiet
        } else {
            fetch_mode
        };
        let object_class = self.get_object_class(&object_handle);
        let property_slot = self.locate_property(
            &object_class,
            property_name,
            current_frame.scope_class.as_ref(),
            fetch_mode == FetchMode::Quiet,
        );
        if let Some(hooked_property) =
            find_active_hook(&property_slot, current_frame, &object_handle)
        {
            match &hooked_property.get_hook {
                Some(get_hook) => {
                    return self.call_magic_method(
                        current_frame,
                        &object_handle,
                        get_hook,
                        None,
                        Vec::new(),
                        line_number,
                    );
                }
                None if hooked_property.is_virtual => {
                    return Err(make_hook_error(
                        &object_class,
                        property_name,
                        "is write-only",
                    ));
                }
                None => {}
            }
        }
        if object_handle.is_lazy()
            && let Some(target_object) = self.redirect_lazy_access(
                current_frame,
                &object_handle,
                get_slot_key(&property_slot, property_name).as_ref(),
            )?
        {
            return self.read_object_property(
                current_frame,
                &PhpValue::Object(target_object),
                property_name,
                fetch_mode,
                line_number,
            );
        }
        if let Some(table_key) = get_slot_key(&property_slot, property_name)
            && let Some(property_value) = object_handle.read_property(&table_key)
        {
            if matches!(property_value, PhpValue::Uninitialized) {
                if fetch_mode == FetchMode::Quiet {
                    return Ok(PhpValue::Null);
                }
                if let PropertySlot::Declared(runtime_property) = &property_slot {
                    return Err(Self::make_uninitialized_error(runtime_property));
                }
            }
            return Ok(property_value.into_resolved_value());
        }
        if has_element_properties(&object_handle) && fetch_mode != FetchMode::Write {
            return self.fetch_object_dimension(
                current_frame,
                &object_handle,
                &PhpValue::String(property_name.clone()),
                fetch_mode,
                line_number,
            );
        }
        if let Some(native_payload) = object_handle.get_native_payload()
            && let Some(property_value) = native_payload.read_missing_property(property_name)
        {
            return Ok(property_value);
        }
        if let Some(get_method) = object_class.magic_method_set.get_method.clone()
            && !self.is_magic_guarded(&object_handle, MagicGuardKind::Get, property_name)
        {
            if fetch_mode == FetchMode::Quiet
                && let Some(isset_method) = object_class.magic_method_set.isset_method.clone()
                && !self.is_magic_guarded(&object_handle, MagicGuardKind::Isset, property_name)
            {
                let isset_result = self.call_magic_method(
                    current_frame,
                    &object_handle,
                    &isset_method,
                    Some((MagicGuardKind::Isset, property_name.clone())),
                    vec![PhpValue::String(property_name.clone())],
                    line_number,
                )?;
                if !convert_to_bool(&isset_result, &mut self.diagnostic_items) {
                    return Ok(PhpValue::Null);
                }
            }
            return self.call_magic_method(
                current_frame,
                &object_handle,
                &get_method,
                Some((MagicGuardKind::Get, property_name.clone())),
                vec![PhpValue::String(property_name.clone())],
                line_number,
            );
        }
        if !matches!(property_slot, PropertySlot::Inaccessible(_))
            && let Some(target_object) =
                self.redirect_missing_access(current_frame, &object_handle)?
        {
            return self.read_object_property(
                current_frame,
                &PhpValue::Object(target_object),
                property_name,
                fetch_mode,
                line_number,
            );
        }
        match property_slot {
            PropertySlot::Inaccessible(_) if fetch_mode == FetchMode::Quiet => Ok(PhpValue::Null),
            PropertySlot::Inaccessible(visibility) => Err(make_inaccessible_error(
                visibility,
                &object_class,
                property_name,
            )),
            property_slot if fetch_mode == FetchMode::Write => {
                // `$o->p->q = v` creates `$o->p` (as null) first.
                if !matches!(property_slot, PropertySlot::Declared(_)) {
                    self.report_dynamic_property(&object_class, property_name)?;
                }
                if let Some(table_key) = get_slot_key(&property_slot, property_name) {
                    store_property_value(&object_handle, table_key, PhpValue::Null);
                }
                Ok(PhpValue::Null)
            }
            PropertySlot::Declared(runtime_property)
                if runtime_property.property_type.is_some() && fetch_mode != FetchMode::Quiet =>
            {
                Err(Self::make_uninitialized_error(&runtime_property))
            }
            _ => {
                if matches!(fetch_mode, FetchMode::Read | FetchMode::Destructure) {
                    self.diagnostic_items
                        .push(RuntimeDiagnostic::create_warning(format!(
                            "Undefined property: {}::${}",
                            object_class.get_name_text(),
                            property_name.convert_to_lossy_text()
                        )));
                }
                Ok(PhpValue::Null)
            }
        }
    }

    /// `$o->p = value`.
    pub(super) fn write_object_property(
        &mut self,
        current_frame: &mut CallFrame,
        object_value: &PhpValue,
        property_name: &PhpString,
        new_value: PhpValue,
        line_number: u32,
    ) -> Result<PhpValue, RaisedError> {
        let PhpValue::Object(object_handle) = object_value.resolve_reference() else {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Attempt to assign property \"{}\" on {}",
                    property_name.convert_to_lossy_text(),
                    describe_value_type(object_value)
                ),
            )
            .into());
        };
        // php-src works on the object in place.
        let object_handle = nphp_runtime::php_object::EngineObjectCopy::create_copy(object_handle);
        if let Some(property_handler) = nphp_ext_api::find_property_handler(&object_handle) {
            let written_value = new_value.clone();
            if let Some(hook_result) =
                self.run_property_hook(Some(current_frame), |native_context| {
                    (property_handler.write_property)(
                        native_context,
                        &object_handle,
                        property_name,
                        written_value,
                    )
                })
            {
                return hook_result.map(|()| new_value);
            }
        }
        let object_class = self.get_object_class(&object_handle);
        check_enum_write(&object_class, &object_handle, property_name, "modify")?;
        check_payload_write(&object_handle, &object_class, property_name, false)?;
        let property_slot = self.locate_property(
            &object_class,
            property_name,
            current_frame.scope_class.as_ref(),
            false,
        );
        if let Some(hooked_property) =
            find_active_hook(&property_slot, current_frame, &object_handle)
        {
            match &hooked_property.set_hook {
                Some(set_hook) => {
                    self.call_magic_method(
                        current_frame,
                        &object_handle,
                        set_hook,
                        None,
                        vec![new_value.clone()],
                        line_number,
                    )?;
                    return Ok(new_value);
                }
                None if hooked_property.is_virtual => {
                    return Err(make_hook_error(
                        &object_class,
                        property_name,
                        "is read-only",
                    ));
                }
                None => {}
            }
        }
        let table_key = get_slot_key(&property_slot, property_name);
        if object_handle.is_lazy()
            && let Some(target_object) =
                self.redirect_lazy_access(current_frame, &object_handle, table_key.as_ref())?
        {
            return self.write_object_property(
                current_frame,
                &PhpValue::Object(target_object),
                property_name,
                new_value,
                line_number,
            );
        }
        if let Some(table_key) = &table_key
            && object_handle.read_property(table_key).is_some()
        {
            let new_value = match &property_slot {
                PropertySlot::Declared(runtime_property) => self.check_property_write(
                    current_frame,
                    runtime_property,
                    &object_handle,
                    new_value,
                )?,
                _ => new_value,
            };
            store_property_value(&object_handle, table_key.clone(), new_value.clone());
            return Ok(new_value);
        }
        if has_element_properties(&object_handle) {
            self.call_array_access_method(
                Some(&mut *current_frame),
                &object_handle,
                b"offsetset",
                vec![PhpValue::String(property_name.clone()), new_value.clone()],
                line_number,
            )?;
            return Ok(new_value);
        }
        if let Some(set_method) = object_class.magic_method_set.set_method.clone()
            && !self.is_magic_guarded(&object_handle, MagicGuardKind::Set, property_name)
        {
            self.call_magic_method(
                current_frame,
                &object_handle,
                &set_method,
                Some((MagicGuardKind::Set, property_name.clone())),
                vec![PhpValue::String(property_name.clone()), new_value.clone()],
                line_number,
            )?;
            return Ok(new_value);
        }
        if !matches!(property_slot, PropertySlot::Inaccessible(_))
            && let Some(target_object) =
                self.redirect_missing_access(current_frame, &object_handle)?
        {
            return self.write_object_property(
                current_frame,
                &PhpValue::Object(target_object),
                property_name,
                new_value,
                line_number,
            );
        }
        match (property_slot, table_key) {
            (PropertySlot::Inaccessible(visibility), _) => Err(make_inaccessible_error(
                visibility,
                &object_class,
                property_name,
            )),
            (property_slot, Some(table_key)) => {
                let new_value = match &property_slot {
                    PropertySlot::Declared(runtime_property) => self.check_property_write(
                        current_frame,
                        runtime_property,
                        &object_handle,
                        new_value,
                    )?,
                    _ => {
                        self.report_dynamic_property(&object_class, property_name)?;
                        new_value
                    }
                };
                store_property_value(&object_handle, table_key, new_value.clone());
                Ok(new_value)
            }
            (_, None) => unreachable!("only inaccessible properties have no key"),
        }
    }

    /// `isset($o->p)`.
    pub(super) fn isset_object_property(
        &mut self,
        current_frame: &mut CallFrame,
        object_value: &PhpValue,
        property_name: &PhpString,
        line_number: u32,
    ) -> Result<bool, RaisedError> {
        let PhpValue::Object(object_handle) = object_value.resolve_reference() else {
            return Ok(false);
        };
        // php-src works on the object in place.
        let object_handle = nphp_runtime::php_object::EngineObjectCopy::create_copy(object_handle);
        if let Some(property_handler) = nphp_ext_api::find_property_handler(&object_handle)
            && let Some(hook_result) =
                self.run_property_hook(Some(current_frame), |native_context| {
                    (property_handler.has_property)(
                        native_context,
                        &object_handle,
                        property_name,
                        nphp_ext_api::PropertyCheckKind::IsSet,
                    )
                })
        {
            return hook_result;
        }
        let object_class = self.get_object_class(&object_handle);
        let property_slot = self.find_property_slot(
            &object_class,
            property_name.get_byte_slice(),
            current_frame.scope_class.as_ref(),
        );
        if let Some(hooked_property) =
            find_active_hook(&property_slot, current_frame, &object_handle)
        {
            let Some(get_hook) = &hooked_property.get_hook else {
                if hooked_property.is_virtual {
                    return Ok(false);
                }
                return Ok(object_handle
                    .read_property(&hooked_property.table_key)
                    .is_some_and(|property_value| {
                        !matches!(property_value.resolve_reference(), PhpValue::Null)
                    }));
            };
            let property_value = self.call_magic_method(
                current_frame,
                &object_handle,
                get_hook,
                None,
                Vec::new(),
                line_number,
            )?;
            return Ok(!matches!(property_value, PhpValue::Null));
        }
        if object_handle.is_lazy()
            && let Some(target_object) = self.redirect_lazy_access(
                current_frame,
                &object_handle,
                get_slot_key(&property_slot, property_name).as_ref(),
            )?
        {
            return self.isset_object_property(
                current_frame,
                &PhpValue::Object(target_object),
                property_name,
                line_number,
            );
        }
        if let Some(table_key) = get_slot_key(&property_slot, property_name)
            && let Some(property_value) = object_handle.read_property(&table_key)
        {
            // Copies made only to look at the value.
            let resolved_value = nphp_runtime::php_value::EngineCopy::create_copy(
                property_value.resolve_reference(),
            );
            property_value.drop_engine_copy();
            return Ok(!matches!(
                resolved_value.get_value(),
                PhpValue::Null | PhpValue::Uninitialized
            ));
        }
        if has_element_properties(&object_handle) {
            let isset_value = self.fetch_object_dimension(
                current_frame,
                &object_handle,
                &PhpValue::String(property_name.clone()),
                FetchMode::IssetCheck,
                line_number,
            )?;
            return Ok(!matches!(isset_value, PhpValue::Null));
        }
        if let Some(native_payload) = object_handle.get_native_payload()
            && let Some(property_value) = native_payload.read_missing_property(property_name)
        {
            return Ok(!matches!(property_value, PhpValue::Null));
        }
        if let Some(isset_method) = object_class.magic_method_set.isset_method.clone()
            && !self.is_magic_guarded(&object_handle, MagicGuardKind::Isset, property_name)
        {
            let isset_result = self.call_magic_method(
                current_frame,
                &object_handle,
                &isset_method,
                Some((MagicGuardKind::Isset, property_name.clone())),
                vec![PhpValue::String(property_name.clone())],
                line_number,
            )?;
            return Ok(convert_to_bool(&isset_result, &mut self.diagnostic_items));
        }
        if !matches!(property_slot, PropertySlot::Inaccessible(_))
            && let Some(target_object) =
                self.redirect_missing_access(current_frame, &object_handle)?
        {
            return self.isset_object_property(
                current_frame,
                &PhpValue::Object(target_object),
                property_name,
                line_number,
            );
        }
        Ok(false)
    }

    /// `unset($o->p)`.
    pub(super) fn unset_object_property(
        &mut self,
        current_frame: &mut CallFrame,
        object_value: &PhpValue,
        property_name: &PhpString,
        line_number: u32,
    ) -> Result<(), RaisedError> {
        let PhpValue::Object(object_handle) = object_value.resolve_reference() else {
            return Ok(());
        };
        // php-src works on the object in place.
        let object_handle = nphp_runtime::php_object::EngineObjectCopy::create_copy(object_handle);
        if let Some(property_handler) = nphp_ext_api::find_property_handler(&object_handle)
            && let Some(hook_result) =
                self.run_property_hook(Some(current_frame), |native_context| {
                    (property_handler.unset_property)(native_context, &object_handle, property_name)
                })
        {
            return hook_result;
        }
        let object_class = self.get_object_class(&object_handle);
        check_enum_write(&object_class, &object_handle, property_name, "unset")?;
        check_payload_write(&object_handle, &object_class, property_name, true)?;
        let property_slot = self.locate_property(
            &object_class,
            property_name,
            current_frame.scope_class.as_ref(),
            false,
        );
        if find_active_hook(&property_slot, current_frame, &object_handle).is_some() {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Cannot unset hooked property {}::${}",
                    object_class.get_name_text(),
                    property_name.convert_to_lossy_text()
                ),
            )
            .into());
        }
        if object_handle.is_lazy()
            && let Some(target_object) = self.redirect_lazy_access(
                current_frame,
                &object_handle,
                get_slot_key(&property_slot, property_name).as_ref(),
            )?
        {
            return self.unset_object_property(
                current_frame,
                &PhpValue::Object(target_object),
                property_name,
                line_number,
            );
        }
        if let PropertySlot::Declared(runtime_property) = &property_slot
            && runtime_property.is_readonly
        {
            let is_initialized = object_handle
                .read_property(&runtime_property.table_key)
                .is_some_and(|property_value| !matches!(property_value, PhpValue::Uninitialized));
            let is_own_scope = current_frame
                .scope_class
                .as_ref()
                .is_some_and(|scope_class| {
                    scope_class.class_id == runtime_property.declaring_class_id
                });
            if is_initialized || !is_own_scope {
                return Err(ThrownError::create_error(
                    "Error",
                    format!(
                        "Cannot unset readonly property {}::${}",
                        get_display_class_name(&runtime_property.declaring_class_name),
                        property_name.convert_to_lossy_text()
                    ),
                )
                .into());
            }
        }
        // A typed property keeps its place, uninitialized.
        if let PropertySlot::Declared(runtime_property) = &property_slot
            && runtime_property.property_type.is_some()
            && object_handle
                .read_property(&runtime_property.table_key)
                .is_some()
        {
            let old_value = object_handle.update_property_table(|property_table| {
                property_table
                    .get_value_mut(&ArrayKey::String(runtime_property.table_key.clone()))
                    .map(|property_value| {
                        std::mem::replace(property_value, PhpValue::Uninitialized)
                    })
            });
            drop(old_value);
            return Ok(());
        }
        if let Some(table_key) = get_slot_key(&property_slot, property_name)
            && object_handle.read_property(&table_key).is_some()
        {
            let removed_value = object_handle.remove_property(&table_key);
            drop(removed_value);
            return Ok(());
        }
        if has_element_properties(&object_handle) {
            self.call_array_access_method(
                Some(&mut *current_frame),
                &object_handle,
                b"offsetunset",
                vec![PhpValue::String(property_name.clone())],
                line_number,
            )?;
            return Ok(());
        }
        if let Some(unset_method) = object_class.magic_method_set.unset_method.clone()
            && !self.is_magic_guarded(&object_handle, MagicGuardKind::Unset, property_name)
        {
            self.call_magic_method(
                current_frame,
                &object_handle,
                &unset_method,
                Some((MagicGuardKind::Unset, property_name.clone())),
                vec![PhpValue::String(property_name.clone())],
                line_number,
            )?;
            return Ok(());
        }
        if let PropertySlot::Inaccessible(visibility) = property_slot {
            return Err(make_inaccessible_error(
                visibility,
                &object_class,
                property_name,
            ));
        }
        if let Some(target_object) = self.redirect_missing_access(current_frame, &object_handle)? {
            return self.unset_object_property(
                current_frame,
                &PhpValue::Object(target_object),
                property_name,
                line_number,
            );
        }
        Ok(())
    }

    /// Resolves where an element path starts, for writing into it.
    pub(super) fn resolve_path_root(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        element_path: &ElementPath,
        root_purpose: RootPurpose,
        line_number: u32,
    ) -> Result<ResolvedRoot, RaisedError> {
        let has_dimension = !element_path.dimension_items.is_empty();
        match element_path.path_root {
            PathRoot::Variable(variable_slot) => Ok(ResolvedRoot::Variable(variable_slot)),
            PathRoot::StaticProperty { .. } | PathRoot::DynamicStaticProperty { .. } => {
                let static_property = self.find_path_static_property(
                    compiled_function,
                    current_frame,
                    element_path,
                    line_number,
                )?;
                let property_name = static_property.property_name.clone();
                if has_dimension && root_purpose != RootPurpose::Unset {
                    let current_value = static_property.value_cell.borrow().get_value();
                    let declaring_class =
                        self.class_items[static_property.declaring_class_id as usize].clone();
                    self.check_array_auto_init(
                        static_property.property_type.as_ref(),
                        &current_value,
                        &super::type_operation::TypeScope {
                            self_class: Some(declaring_class.clone()),
                            static_class: Some(declaring_class),
                        },
                        &static_property.declaring_class_name,
                        &property_name,
                    )?;
                    // `A::$list[] = 1` starts the array of a typed property
                    // that has no value yet.
                    if matches!(current_value, PhpValue::Uninitialized) {
                        static_property
                            .value_cell
                            .borrow()
                            .set_value(PhpValue::Null);
                    }
                }
                Ok(ResolvedRoot::StaticProperty(static_property))
            }
            PathRoot::Property {
                object_operand,
                property_name,
            } => {
                let object_value = read_operand_quietly(current_frame, object_operand);
                let property_name =
                    self.read_member_name(compiled_function, current_frame, property_name)?;
                let resolved_root = self.resolve_property_root(
                    current_frame,
                    &object_value,
                    &property_name,
                    root_purpose,
                    has_dimension,
                    line_number,
                );
                object_value.drop_engine_copy();
                resolved_root
            }
        }
    }

    /// Runs `element_action` at the end of a path from a resolved root. An
    /// `ArrayAccess` object on the way is handled as `object_path_mode`
    /// says.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_path_action<R>(
        &mut self,
        current_frame: &mut CallFrame,
        resolved_root: ResolvedRoot,
        path_key_item_slice: &[PathKey],
        keep_final_reference: bool,
        object_path_mode: ObjectPathMode,
        line_number: u32,
        element_action: &mut ElementAction<'_, R>,
    ) -> Result<R, RaisedError> {
        let diagnostic_items = &mut self.diagnostic_items;
        let path_outcome = match resolved_root {
            ResolvedRoot::Variable(variable_slot) => modify_path(
                super::get_root_value(current_frame, variable_slot),
                path_key_item_slice,
                keep_final_reference,
                diagnostic_items,
                element_action,
            )?,
            ResolvedRoot::StaticProperty(static_property) => {
                let mut root_value =
                    PhpValue::Reference(static_property.value_cell.borrow().clone());
                modify_path(
                    &mut root_value,
                    path_key_item_slice,
                    keep_final_reference,
                    diagnostic_items,
                    element_action,
                )?
            }
            ResolvedRoot::Table(object_handle, table_key) => {
                object_handle.update_property_table(|property_table| {
                    let property_value = property_table
                        .get_value_mut(&ArrayKey::String(table_key))
                        .expect("the root was resolved to a present property");
                    modify_path(
                        property_value,
                        path_key_item_slice,
                        keep_final_reference,
                        diagnostic_items,
                        element_action,
                    )
                })?
            }
            ResolvedRoot::Detached(mut detached_value) => modify_path(
                &mut detached_value,
                path_key_item_slice,
                keep_final_reference,
                diagnostic_items,
                element_action,
            )?,
            ResolvedRoot::Magic(..) | ResolvedRoot::Missing => {
                unreachable!("handled by the caller")
            }
        };
        match path_outcome {
            PathOutcome::Done(action_result) => Ok(action_result),
            PathOutcome::ObjectReached {
                object_handle,
                key_index,
            } => self.finish_object_path(
                current_frame,
                object_handle,
                path_key_item_slice,
                key_index,
                keep_final_reference,
                object_path_mode,
                element_action,
                line_number,
            ),
        }
    }

    /// Unsets the element at the end of a path from a resolved root.
    pub(super) fn apply_path_unset(
        &mut self,
        current_frame: &mut CallFrame,
        resolved_root: ResolvedRoot,
        path_key_item_slice: &[PathKey],
        line_number: u32,
    ) -> Result<(), RaisedError> {
        let diagnostic_items = &mut self.diagnostic_items;
        let path_outcome = match resolved_root {
            ResolvedRoot::Variable(variable_slot) => {
                match current_frame.get_slot_mut(variable_slot) {
                    Some(root_value) => {
                        unset_path(root_value, path_key_item_slice, diagnostic_items)?
                    }
                    None => PathOutcome::Done(()),
                }
            }
            // `unset(A::$p['k'])` on a typed property with no value yet does
            // nothing.
            ResolvedRoot::StaticProperty(static_property)
                if matches!(
                    static_property.value_cell.borrow().get_value(),
                    PhpValue::Uninitialized
                ) =>
            {
                PathOutcome::Done(())
            }
            ResolvedRoot::StaticProperty(static_property) => {
                let mut root_value =
                    PhpValue::Reference(static_property.value_cell.borrow().clone());
                unset_path(&mut root_value, path_key_item_slice, diagnostic_items)?
            }
            ResolvedRoot::Table(object_handle, table_key) => {
                object_handle.update_property_table(|property_table| {
                    match property_table.get_value_mut(&ArrayKey::String(table_key)) {
                        Some(property_value) => {
                            unset_path(property_value, path_key_item_slice, diagnostic_items)
                        }
                        None => Ok(PathOutcome::Done(())),
                    }
                })?
            }
            ResolvedRoot::Detached(mut detached_value) => {
                unset_path(&mut detached_value, path_key_item_slice, diagnostic_items)?
            }
            ResolvedRoot::Magic(..) | ResolvedRoot::Missing => PathOutcome::Done(()),
        };
        match path_outcome {
            PathOutcome::Done(()) => Ok(()),
            PathOutcome::ObjectReached {
                object_handle,
                key_index,
            } => self.finish_object_unset(
                current_frame,
                object_handle,
                path_key_item_slice,
                key_index,
                line_number,
            ),
        }
    }

    /// The reference cell of a whole property (`$r = &$o->p`), making the
    /// property a reference first if needed.
    pub(super) fn take_root_reference(&mut self, resolved_root: ResolvedRoot) -> PhpReference {
        match resolved_root {
            ResolvedRoot::Table(object_handle, table_key) => {
                object_handle.update_property_table(|property_table| {
                    let property_value = property_table
                        .get_value_mut(&ArrayKey::String(table_key))
                        .expect("the root was resolved to a present property");
                    match property_value {
                        PhpValue::Reference(php_reference) => php_reference.clone(),
                        plain_value => {
                            let php_reference =
                                PhpReference::create_reference(std::mem::take(plain_value));
                            *plain_value = PhpValue::Reference(php_reference.clone());
                            php_reference
                        }
                    }
                })
            }
            ResolvedRoot::StaticProperty(static_property) => {
                static_property.value_cell.borrow().clone()
            }
            ResolvedRoot::Detached(detached_value) => {
                PhpReference::create_reference(detached_value.resolve_reference())
            }
            ResolvedRoot::Variable(_) | ResolvedRoot::Magic(..) | ResolvedRoot::Missing => {
                PhpReference::create_reference(PhpValue::Null)
            }
        }
    }

    /// Binds a whole property to a reference cell (`$o->p = &$x`).
    pub(super) fn bind_root_reference(
        &mut self,
        resolved_root: ResolvedRoot,
        php_reference: PhpReference,
    ) {
        match resolved_root {
            ResolvedRoot::Table(object_handle, table_key) => {
                let old_value = object_handle.update_property_table(|property_table| {
                    property_table
                        .get_value_mut(&ArrayKey::String(table_key))
                        .map(|property_value| {
                            std::mem::replace(property_value, PhpValue::Reference(php_reference))
                        })
                });
                drop(old_value);
            }
            ResolvedRoot::StaticProperty(static_property) => {
                let old_cell = static_property.value_cell.replace(php_reference);
                drop(old_cell);
            }
            _ => {}
        }
    }

    /// Reads the value at the root of a path, as an expression would.
    pub(super) fn read_path_root(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        element_path: &ElementPath,
        line_number: u32,
    ) -> Result<PhpValue, RaisedError> {
        match element_path.path_root {
            PathRoot::Variable(variable_slot) => Ok(self.read_operand(
                compiled_function,
                current_frame,
                nphp_compiler::bytecode::Operand::Variable(variable_slot),
            )),
            PathRoot::Property {
                object_operand,
                property_name,
            } => {
                let object_value =
                    self.read_operand(compiled_function, current_frame, object_operand);
                let property_name =
                    self.read_member_name(compiled_function, current_frame, property_name)?;
                self.read_object_property(
                    current_frame,
                    &object_value,
                    &property_name,
                    FetchMode::Read,
                    line_number,
                )
            }
            PathRoot::StaticProperty { .. } | PathRoot::DynamicStaticProperty { .. } => {
                let static_property = self.find_path_static_property(
                    compiled_function,
                    current_frame,
                    element_path,
                    line_number,
                )?;
                let property_value = static_property.value_cell.borrow().get_value();
                if matches!(property_value, PhpValue::Uninitialized) {
                    return Err(Self::make_static_uninitialized_error(
                        &static_property,
                        &static_property.property_name,
                    ));
                }
                Ok(property_value)
            }
        }
    }

    /// The static property a path starts at: `A::$p[...]`, or
    /// `A::$$name[...]`, whose name is converted to a string first (as
    /// ZEND_FETCH_STATIC_PROP_W does).
    fn find_path_static_property(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        element_path: &ElementPath,
        line_number: u32,
    ) -> Result<Rc<RuntimeStaticProperty>, RaisedError> {
        let (class_reference, property_name) = match element_path.path_root {
            PathRoot::StaticProperty {
                class_reference,
                property_name_index,
            } => (
                class_reference,
                read_constant_name(compiled_function, property_name_index).to_vec(),
            ),
            PathRoot::DynamicStaticProperty {
                class_reference,
                name_operand,
            } => {
                let name_value = self.read_operand(compiled_function, current_frame, name_operand);
                let property_name =
                    self.convert_value_to_text(current_frame, &name_value, line_number)?;
                (class_reference, property_name.get_byte_slice().to_vec())
            }
            _ => unreachable!("only called for static property roots"),
        };
        Ok(self
            .find_static_property(
                compiled_function,
                current_frame,
                &class_reference,
                &property_name,
                false,
                line_number,
            )?
            .expect("only a quiet lookup gives none"))
    }

    /// A property name operand as a string.
    pub(super) fn read_member_name(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &CallFrame,
        member_name: MemberNameOperand,
    ) -> Result<PhpString, RaisedError> {
        match member_name {
            MemberNameOperand::Constant(name_index) => {
                match &current_frame.function_cache.constant_value_items[name_index as usize] {
                    PhpValue::String(member_name) => Ok(member_name.clone()),
                    _ => unreachable!("a member name constant is a string"),
                }
            }
            MemberNameOperand::Dynamic(name_operand) => {
                let name_value = self.read_operand(compiled_function, current_frame, name_operand);
                Ok(convert_operand_to_string(
                    &name_value,
                    &self.runtime_setting,
                    &mut self.diagnostic_items,
                )?)
            }
        }
    }

    /// The text of a value for `echo`, string interpolation and casts:
    /// objects use `__toString`.
    pub(super) fn convert_value_to_text(
        &mut self,
        current_frame: &mut CallFrame,
        php_value: &PhpValue,
        line_number: u32,
    ) -> Result<PhpString, RaisedError> {
        if let PhpValue::Object(object_handle) = php_value.resolve_reference() {
            let object_class = self.get_object_class(&object_handle);
            if let Some(to_string_method) = object_class.magic_method_set.to_string_method.clone() {
                let text_value = self.call_magic_method(
                    current_frame,
                    &object_handle,
                    &to_string_method,
                    None,
                    Vec::new(),
                    line_number,
                )?;
                return match text_value {
                    PhpValue::String(text_string) => Ok(text_string),
                    PhpValue::Int(_) | PhpValue::Float(_) | PhpValue::Bool(_) => {
                        Ok(convert_operand_to_string(
                            &text_value,
                            &self.runtime_setting,
                            &mut self.diagnostic_items,
                        )?)
                    }
                    other_value => Err(ThrownError::create_error(
                        "TypeError",
                        format!(
                            "{}::__toString(): Return value must be of type string, {} returned",
                            to_string_method
                                .declaring_class_name
                                .convert_to_lossy_text(),
                            describe_value_type(&other_value)
                        ),
                    )
                    .into()),
                };
            }
        }
        Ok(convert_operand_to_string(
            php_value,
            &self.runtime_setting,
            &mut self.diagnostic_items,
        )?)
    }

    /// An object turned into its string (`__toString`) so an operator
    /// that needs a string can use it; other values unchanged.
    pub(super) fn prepare_text_operand(
        &mut self,
        current_frame: &mut CallFrame,
        php_value: PhpValue,
        line_number: u32,
    ) -> Result<PhpValue, RaisedError> {
        if matches!(php_value.resolve_reference(), PhpValue::Object(_)) {
            return Ok(PhpValue::String(self.convert_value_to_text(
                current_frame,
                &php_value,
                line_number,
            )?));
        }
        Ok(php_value)
    }

    /// `foreach ($object as $k => $v)`: the properties code in the
    /// current scope can see, by their plain names.
    pub(super) fn collect_visible_properties(
        &self,
        object_handle: &ObjectHandle,
        current_frame: &CallFrame,
    ) -> PhpArray {
        self.collect_scoped_properties(object_handle, current_frame.scope_class.as_ref())
    }

    /// The properties code in `scope_class` (none: the global scope) can
    /// see, by name (`get_object_vars()`).
    pub(super) fn collect_scoped_properties(
        &self,
        object_handle: &ObjectHandle,
        scope_class: Option<&Rc<RuntimeClass>>,
    ) -> PhpArray {
        let object_class = self.get_object_class(object_handle);
        let mut visible_array = PhpArray::create_empty();
        for (property_key, property_value) in
            object_handle.get_property_table().iterate_entry_items()
        {
            if matches!(property_value, PhpValue::Uninitialized) {
                continue;
            }
            let ArrayKey::String(table_key) = &property_key else {
                visible_array.set_value(property_key.clone(), property_value.resolve_reference());
                continue;
            };
            let key_bytes = table_key.get_byte_slice();
            let property_name = match key_bytes.strip_prefix(b"\0") {
                Some(mangled_rest) => {
                    match mangled_rest.iter().rposition(|key_byte| *key_byte == 0) {
                        Some(split_index) => &mangled_rest[split_index + 1..],
                        None => continue,
                    }
                }
                None => key_bytes,
            };
            let is_visible =
                match self.find_property_slot(&object_class, property_name, scope_class) {
                    PropertySlot::Declared(visible_property) => {
                        visible_property.table_key == *table_key
                    }
                    PropertySlot::Dynamic | PropertySlot::StaticAsDynamic => {
                        key_bytes == property_name
                    }
                    PropertySlot::Inaccessible(_) => false,
                };
            if is_visible {
                visible_array.set_value(
                    ArrayKey::String(PhpString::from(property_name)),
                    property_value.resolve_reference(),
                );
            }
        }
        visible_array
    }

    /// An object with `__toString` turned into its string, for comparing
    /// it with a string; anything else unchanged.
    pub(super) fn prepare_comparable_object(
        &mut self,
        current_frame: &mut CallFrame,
        php_value: PhpValue,
        line_number: u32,
    ) -> Result<PhpValue, RaisedError> {
        if let PhpValue::Object(object_handle) = &php_value
            && self
                .get_object_class(object_handle)
                .magic_method_set
                .to_string_method
                .is_some()
        {
            return self.prepare_text_operand(current_frame, php_value, line_number);
        }
        Ok(php_value)
    }

    /// php-src's `zend_compare()` of two arrays or two objects: an object
    /// met against a string at any depth compares as its `__toString()`.
    /// The first exception `__toString()` throws ends the comparison.
    pub(super) fn compare_nested_values(
        &mut self,
        current_frame: &mut CallFrame,
        left_value: &PhpValue,
        right_value: &PhpValue,
        line_number: u32,
    ) -> Result<i32, RaisedError> {
        let (compare_result, diagnostic_items, raised_error) =
            self.compare_with_object_text(current_frame, left_value, right_value, line_number);
        self.diagnostic_items.extend(diagnostic_items);
        match raised_error {
            Some(text_error) => Err(text_error),
            None => Ok(compare_result),
        }
    }

    /// php-src's `zend_compare()`, where an object compared with a string
    /// is its `__toString()`: the result, what the comparison warns
    /// about, and the exception `__toString()` threw, if one did.
    pub(super) fn compare_with_object_text(
        &mut self,
        current_frame: &mut CallFrame,
        left_value: &PhpValue,
        right_value: &PhpValue,
        line_number: u32,
    ) -> (i32, Vec<RuntimeDiagnostic>, Option<RaisedError>) {
        let runtime_setting = self.runtime_setting;
        let mut diagnostic_items = Vec::new();
        let mut raised_error = None;
        let compare_result = nphp_runtime::value_comparison::compare_value_pair_with_text(
            left_value,
            right_value,
            &runtime_setting,
            &mut diagnostic_items,
            &mut |object_handle| {
                if raised_error.is_some() {
                    return Some(PhpString::default());
                }
                self.get_object_class(object_handle)
                    .magic_method_set
                    .to_string_method
                    .as_ref()?;
                match self.convert_value_to_text(
                    current_frame,
                    &PhpValue::Object(object_handle.clone()),
                    line_number,
                ) {
                    Ok(object_text) => Some(object_text),
                    Err(text_error) => {
                        raised_error = Some(text_error);
                        Some(PhpString::default())
                    }
                }
            },
        );
        (compare_result, diagnostic_items, raised_error)
    }

    /// Runs a PHP function to completion in the middle of an instruction
    /// and returns its value. `parked_frame` is the running frame: it goes
    /// back on the stack while the call runs, so stack traces show it.
    pub(super) fn run_nested_call(
        &mut self,
        mut parked_frame: Option<&mut CallFrame>,
        pending_call: PendingCall,
        call_line: u32,
    ) -> Result<PhpValue, RaisedError> {
        let resume_entry = self.nested_resume_entry.take();
        self.flush_diagnostic_items(call_line, parked_frame.as_deref_mut())?;
        let caller_path = match &parked_frame {
            // A built-in function calls from where it was called.
            Some(parked_frame)
                if *parked_frame.function_handle.unit_path
                    == *super::native_extension::STUB_UNIT_PATH =>
            {
                parked_frame.call_path.clone()
            }
            Some(parked_frame) => parked_frame.function_handle.unit_path.clone(),
            None => self.active_unit_path.clone(),
        };
        let is_caller_strict = parked_frame
            .as_ref()
            .is_some_and(|parked_frame| parked_frame.function_handle.get_function().is_strict);
        let is_internal_caller = parked_frame.as_ref().is_some_and(|parked_frame| {
            *parked_frame.function_handle.unit_path == *super::native_extension::STUB_UNIT_PATH
        });
        // The caller's frame goes back on the stack before the call is
        // prepared: coercing the arguments can run user code (`__toString()`
        // of an argument to a built-in), which may read the caller's scope
        // or the global variables.
        let mut parked_frame = parked_frame;
        if let Some(parked_frame) = parked_frame.as_deref_mut() {
            let placeholder_frame = self.create_placeholder_frame(parked_frame);
            let saved_frame = std::mem::replace(parked_frame, placeholder_frame);
            self.frame_items.push(Box::new(saved_frame));
        }
        let prepare_result = self.prepare_call(
            super::CallerInfo {
                caller_path,
                is_caller_strict,
                is_internal_caller,
            },
            pending_call,
            None,
            call_line,
            None,
        );
        let (mut callee_frame, start_error) = match prepare_result {
            Ok(CallStart::Frame(callee_frame)) => (callee_frame, None),
            Ok(CallStart::FrameWithError(callee_frame, raised_error, error_line)) => {
                (callee_frame, Some((raised_error, error_line)))
            }
            Ok(CallStart::Value(Some(result_value))) => {
                self.restore_parked_frame(parked_frame);
                return Ok(result_value);
            }
            Ok(CallStart::Value(None)) => {
                self.restore_parked_frame(parked_frame);
                return Err(RaisedError::from_stop(RunStop::OutputClosed));
            }
            Err(raised_error) => {
                self.restore_parked_frame(parked_frame);
                return Err(raised_error);
            }
        };
        callee_frame.is_call_boundary = true;
        if resume_entry.is_some() {
            callee_frame.resume_trace_entry = resume_entry;
        }
        let run_stop = match start_error {
            // The error is raised inside the callee, which can't catch it.
            Some((raised_error, error_line)) => {
                let thrown_object = self.create_error_object(
                    &raised_error.thrown_error,
                    raised_error
                        .builtin_trace_entry
                        .map(|trace_entry| *trace_entry),
                    &callee_frame,
                    error_line,
                );
                drop(callee_frame);
                RunStop::BoundaryThrown(thrown_object)
            }
            None => {
                self.frame_items.push(callee_frame);
                self.nested_run_depth += 1;
                let run_stop = self.run_frame_stack();
                self.nested_run_depth -= 1;
                run_stop
            }
        };
        match run_stop {
            RunStop::BoundaryReturned(return_value) => {
                self.restore_parked_frame(parked_frame);
                Ok(return_value)
            }
            RunStop::BoundaryThrown(thrown_object) => {
                self.restore_parked_frame(parked_frame);
                Err(RaisedError::from_object(thrown_object))
            }
            other_stop => Err(RaisedError::from_stop(other_stop)),
        }
    }

    /// Puts the frame parked by [`Self::run_nested_call`] back.
    fn restore_parked_frame(&mut self, parked_frame: Option<&mut CallFrame>) {
        if let Some(parked_frame) = parked_frame {
            *parked_frame = *self.frame_items.pop().expect("the parked frame");
            self.active_unit_path = parked_frame.function_handle.unit_path.clone();
        }
    }

    /// Runs the destructors of objects whose last handle went away.
    pub(super) fn run_pending_destructors(&mut self) -> Option<RunStop> {
        if !super::has_pending_release_items() {
            return None;
        }
        if let Some(run_stop) = self.run_requested_collection() {
            return Some(run_stop);
        }
        loop {
            let pending_handle_items = take_pending_destructor_items();
            // User streams freed without `fclose()` close (php-src's
            // stream resource destructor).
            let pending_close_items = nphp_ext_api::php_stream::take_pending_user_closes();
            // Streams with filters freed without `fclose()` flush their
            // filters and close.
            let dropped_stream_items = nphp_ext_api::php_stream::take_dropped_stream_items();
            if pending_handle_items.is_empty()
                && pending_close_items.is_empty()
                && dropped_stream_items.is_empty()
            {
                return None;
            }
            for dropped_stream in dropped_stream_items {
                if let Err(raised_error) = self.run_stream_cleanup(|native_context| {
                    dropped_stream.finish_stream(native_context)
                }) && let Some(run_stop) = self.convert_raised_error(raised_error, true)
                {
                    return Some(run_stop);
                }
            }
            for (object_handle, method_name) in pending_close_items {
                if let Err(raised_error) = self.call_stream_method(&object_handle, method_name)
                    && let Some(run_stop) = self.convert_raised_error(raised_error, true)
                {
                    return Some(run_stop);
                }
            }
            for object_handle in pending_handle_items {
                if let Err(raised_error) = self.call_destructor(&object_handle)
                    && let Some(run_stop) = self.convert_raised_error(raised_error, true)
                {
                    return Some(run_stop);
                }
            }
        }
    }

    /// Calls a user stream wrapper's method the engine runs itself
    /// (`stream_close()` of a freed stream), when the class has it.
    fn call_stream_method(
        &mut self,
        object_handle: &ObjectHandle,
        method_name: &str,
    ) -> Result<(), RaisedError> {
        let object_class = self.get_object_class(object_handle);
        let Some(runtime_method) = object_class
            .method_map
            .get(method_name.to_ascii_lowercase().as_bytes())
            .cloned()
        else {
            return Ok(());
        };
        let call_line = self.find_current_line();
        let pending_call = self.make_method_call(
            &runtime_method,
            Some(object_handle.clone()),
            object_class,
            Vec::new(),
        );
        self.run_nested_call(None, pending_call, call_line)?;
        Ok(())
    }

    /// What PHP does when the script ends normally or calls `exit`:
    /// unwind the running functions, release global variables holding
    /// the only handle of an object (last declared first, repeatedly),
    /// then run the destructors of all objects still alive, oldest first.
    pub(super) fn run_shutdown_destructors(&mut self) -> Option<RunStop> {
        while self.frame_items.len() > 1 {
            let unwound_frame = self.frame_items.pop();
            drop(unwound_frame);
            if let Some(run_stop) = self.run_pending_destructors() {
                return Some(run_stop);
            }
        }
        if let Some(main_frame) = self.frame_items.first_mut() {
            let temporary_items = std::mem::take(&mut main_frame.temporary_slot_items);
            drop(temporary_items);
        }
        if let Some(run_stop) = self.run_pending_destructors() {
            return Some(run_stop);
        }
        loop {
            let mut released_count = 0;
            let slot_count = self
                .frame_items
                .first()
                .map_or(0, |main_frame| main_frame.variable_slot_items.len());
            for slot_index in (0..slot_count).rev() {
                let Some(main_frame) = self.frame_items.first_mut() else {
                    break;
                };
                let Some(slot_value) = main_frame.variable_slot_items.get_mut(slot_index) else {
                    continue;
                };
                if let Some(PhpValue::Object(object_handle)) = slot_value
                    && object_handle.get_handle_count() == 1
                {
                    let released_value = slot_value.take();
                    drop(released_value);
                    released_count += 1;
                    if let Some(run_stop) = self.run_pending_destructors() {
                        return Some(run_stop);
                    }
                }
            }
            if released_count == 0 {
                break;
            }
        }
        // The objects still alive, by id. The limit is read again at each
        // step, so objects created by these destructors are reached too
        // when their id is higher (php-src's
        // `zend_objects_store_call_destructors`).
        let mut object_id = 1;
        while object_id < get_object_id_limit() {
            if let Some(object_handle) = find_live_object(object_id)
                && object_handle.has_pending_destructor()
            {
                object_handle.mark_destructed();
                if let Err(raised_error) = self.call_destructor(&object_handle) {
                    return self.convert_raised_error(raised_error, false);
                }
                drop(object_handle);
                if let Some(run_stop) = self.run_pending_destructors() {
                    return Some(run_stop);
                }
            }
            object_id += 1;
        }
        None
    }

    /// The end of the request after the extensions' own end (php-src's
    /// `shutdown_executor()`, after `RSHUTDOWN`): the rest of the globals
    /// (last first) and the static properties (classes declared last
    /// first) are freed, an object created since
    /// [`Self::run_shutdown_destructors`] getting its destructor then,
    /// and the request's streams close.
    pub(super) fn release_request_items(&mut self) -> Option<RunStop> {
        let slot_count = self
            .frame_items
            .first()
            .map_or(0, |main_frame| main_frame.variable_slot_items.len());
        for slot_index in (0..slot_count).rev() {
            let released_value = self
                .frame_items
                .first_mut()
                .and_then(|main_frame| main_frame.variable_slot_items.get_mut(slot_index))
                .and_then(Option::take);
            drop(released_value);
            if let Some(run_stop) = self.run_pending_destructors() {
                return Some(run_stop);
            }
        }
        for runtime_class in self.class_items.clone().into_iter().rev() {
            let mut own_static_items: Vec<Rc<RuntimeStaticProperty>> = runtime_class
                .static_property_map
                .values()
                .filter(|static_property| {
                    static_property.declaring_class_id == runtime_class.class_id
                })
                .cloned()
                .collect();
            own_static_items.sort_by_key(|static_property| static_property.declaration_index);
            for static_property in own_static_items {
                let released_value = static_property
                    .value_cell
                    .borrow()
                    .update_value(std::mem::take);
                drop(released_value);
                if let Some(run_stop) = self.run_pending_destructors() {
                    return Some(run_stop);
                }
            }
        }
        // The last directory `opendir()` opened (php-src's
        // `DIRG(default_dir)`) is freed with the request's resources.
        let stream_registry = self
            .extension_registry
            .extension_state
            .get_state::<nphp_ext_api::php_stream::StreamRegistry>();
        let default_directory = stream_registry.default_directory.take();
        drop(default_directory);
        if let Some(run_stop) = self.run_pending_destructors() {
            return Some(run_stop);
        }
        // The streams still open with filters close, so the filters flush
        // (php-src closes every resource at the end of the request).
        if let Err(raised_error) =
            self.run_stream_cleanup(nphp_ext_api::php_stream::close_filtered_streams)
            && let Some(run_stop) = self.convert_raised_error(raised_error, true)
        {
            return Some(run_stop);
        }
        self.run_pending_destructors()
    }

    /// The pending call for `$object->method(...)`.
    pub(super) fn find_instance_method_call(
        &mut self,
        current_frame: &CallFrame,
        object_handle: ObjectHandle,
        method_name: &PhpString,
    ) -> Result<PendingCall, RaisedError> {
        // `$closure->__invoke(...)` is the closure's own call (so its
        // by-reference parameters work).
        if method_name
            .get_byte_slice()
            .eq_ignore_ascii_case(b"__invoke")
            && let Some(closure_payload) =
                super::closure_operation::read_closure_data(&object_handle)
        {
            return Ok(self
                .make_closure_call(super::closure_operation::downcast_closure(&closure_payload)));
        }
        let object_class = self.get_object_class(&object_handle);
        let scope_class = current_frame.scope_class.clone();
        let found_method =
            self.find_callable_method(&object_class, method_name, scope_class.as_ref());
        match found_method {
            Some(runtime_method)
                if self.is_method_visible(&runtime_method, scope_class.as_ref()) =>
            {
                let this_object = (!runtime_method.is_static).then_some(object_handle);
                Ok(self.make_method_call(&runtime_method, this_object, object_class, Vec::new()))
            }
            found_method => {
                if let Some(call_method) = object_class.magic_method_set.call_method.clone() {
                    let mut pending_call = self.make_method_call(
                        &call_method,
                        Some(object_handle),
                        object_class,
                        Vec::new(),
                    );
                    pending_call.magic_name = Some(method_name.clone());
                    return Ok(pending_call);
                }
                // A method the object adds besides its class's (a PDO
                // driver's, found after `__call()` as php-src does).
                if found_method.is_none()
                    && let Some(driver_method) =
                        self.find_driver_method(&object_handle, method_name)
                {
                    return Ok(self.make_method_call(
                        &driver_method,
                        Some(object_handle),
                        object_class,
                        Vec::new(),
                    ));
                }
                // An internal class that forwards the methods it doesn't
                // have (php-src's `get_method` handler of the SPL
                // iterators): the call goes to that object; when it has no
                // such method either, the error names this object's class.
                if found_method.is_none()
                    && let Some(forward_object) = object_handle
                        .get_native_payload()
                        .and_then(|native_payload| native_payload.find_forwarded_object())
                    && !forward_object.is_same_object(&object_handle)
                    && let Ok(pending_call) =
                        self.find_instance_method_call(current_frame, forward_object, method_name)
                {
                    return Ok(pending_call);
                }
                Err(make_method_error(
                    found_method.as_deref(),
                    &object_class,
                    method_name,
                    scope_class.as_ref(),
                ))
            }
        }
    }

    /// The pending call for `Class::method(...)`.
    pub(super) fn find_static_method_call(
        &mut self,
        current_frame: &CallFrame,
        runtime_class: Rc<RuntimeClass>,
        method_name: &PhpString,
        is_forwarding: bool,
    ) -> Result<PendingCall, RaisedError> {
        let scope_class = current_frame.scope_class.clone();
        let this_candidate = current_frame.this_object.clone().filter(|this_object| {
            self.get_object_class(this_object)
                .is_subclass_of(&runtime_class)
        });
        let lower_name = method_name.get_byte_slice().to_ascii_lowercase();
        if lower_name == b"__construct"
            && runtime_class.magic_method_set.constructor_method.is_none()
        {
            return Err(ThrownError::create_error("Error", "Cannot call constructor").into());
        }
        let found_method = runtime_class.method_map.get(&lower_name).cloned();
        match found_method {
            Some(runtime_method)
                if self.is_method_visible(&runtime_method, scope_class.as_ref()) =>
            {
                if runtime_method.is_abstract {
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Cannot call abstract method {}::{}()",
                            runtime_method.declaring_class_name.convert_to_lossy_text(),
                            runtime_method.method_name.convert_to_lossy_text()
                        ),
                    )
                    .into());
                }
                if runtime_method.is_static {
                    if runtime_class.class_flavor == ClassFlavor::Trait {
                        self.diagnostic_items.push(RuntimeDiagnostic::create_deprecation(format!(
                            "Calling static trait method {}::{} is deprecated, it should only be called on a class using the trait",
                            runtime_class.get_name_text(),
                            runtime_method.method_name.convert_to_lossy_text()
                        )));
                    }
                    let called_class = match &current_frame.static_class {
                        Some(static_class)
                            if is_forwarding && static_class.is_subclass_of(&runtime_class) =>
                        {
                            static_class.clone()
                        }
                        _ => runtime_class,
                    };
                    return Ok(self.make_method_call(
                        &runtime_method,
                        None,
                        called_class,
                        Vec::new(),
                    ));
                }
                let Some(this_object) = this_candidate else {
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Non-static method {}::{}() cannot be called statically",
                            runtime_method.declaring_class_name.convert_to_lossy_text(),
                            runtime_method.method_name.convert_to_lossy_text()
                        ),
                    )
                    .into());
                };
                let called_class = self.get_object_class(&this_object);
                Ok(self.make_method_call(
                    &runtime_method,
                    Some(this_object),
                    called_class,
                    Vec::new(),
                ))
            }
            found_method => {
                if let Some(this_object) = this_candidate
                    && let Some(call_method) = runtime_class.magic_method_set.call_method.clone()
                {
                    let called_class = self.get_object_class(&this_object);
                    let mut pending_call = self.make_method_call(
                        &call_method,
                        Some(this_object),
                        called_class,
                        Vec::new(),
                    );
                    pending_call.magic_name = Some(method_name.clone());
                    return Ok(pending_call);
                }
                if let Some(call_static_method) =
                    runtime_class.magic_method_set.call_static_method.clone()
                {
                    if runtime_class.class_flavor == ClassFlavor::Trait {
                        self.diagnostic_items.push(RuntimeDiagnostic::create_deprecation(format!(
                            "Calling static trait method {}::{} is deprecated, it should only be called on a class using the trait",
                            runtime_class.get_name_text(),
                            method_name.convert_to_lossy_text()
                        )));
                    }
                    let mut pending_call =
                        self.make_method_call(&call_static_method, None, runtime_class, Vec::new());
                    pending_call.magic_name = Some(method_name.clone());
                    return Ok(pending_call);
                }
                Err(make_method_error(
                    found_method.as_deref(),
                    &runtime_class,
                    method_name,
                    scope_class.as_ref(),
                ))
            }
        }
    }

    /// A method by name for a call from `scope_class`: a private method of
    /// the calling class wins over the object's own method of the same
    /// name (php-src's `zend_get_parent_private_method`).
    fn find_callable_method(
        &self,
        runtime_class: &Rc<RuntimeClass>,
        method_name: &PhpString,
        scope_class: Option<&Rc<RuntimeClass>>,
    ) -> Option<Rc<RuntimeMethod>> {
        let lower_name = method_name.get_byte_slice().to_ascii_lowercase();
        if let Some(scope_class) = scope_class
            && scope_class.class_id != runtime_class.class_id
            && runtime_class.is_subclass_of(scope_class)
            && let Some(scope_method) = scope_class.method_map.get(&lower_name)
            && scope_method.visibility == MemberVisibility::Private
            && scope_method.declaring_class_id == scope_class.class_id
        {
            return Some(scope_method.clone());
        }
        runtime_class.method_map.get(&lower_name).cloned()
    }

    pub(super) fn is_method_visible(
        &self,
        runtime_method: &RuntimeMethod,
        scope_class: Option<&Rc<RuntimeClass>>,
    ) -> bool {
        match runtime_method.visibility {
            MemberVisibility::Public => true,
            MemberVisibility::Private => scope_class.is_some_and(|scope_class| {
                scope_class.class_id == runtime_method.declaring_class_id
            }),
            MemberVisibility::Protected => {
                self.is_protected_visible(runtime_method.root_class_id, scope_class)
            }
        }
    }

    /// Whether code in `scope_class` can use a protected member declared
    /// in the class `declaring_class_id`: one must extend the other.
    pub(super) fn is_protected_visible(
        &self,
        declaring_class_id: u32,
        scope_class: Option<&Rc<RuntimeClass>>,
    ) -> bool {
        let Some(scope_class) = scope_class else {
            return false;
        };
        let declaring_class = &self.class_items[declaring_class_id as usize];
        scope_class.is_subclass_of(declaring_class) || declaring_class.is_subclass_of(scope_class)
    }

    pub(super) fn is_member_visible(
        &self,
        visibility: MemberVisibility,
        declaring_class_id: u32,
        scope_class: Option<&Rc<RuntimeClass>>,
    ) -> bool {
        match visibility {
            MemberVisibility::Public => true,
            MemberVisibility::Private => {
                scope_class.is_some_and(|scope_class| scope_class.class_id == declaring_class_id)
            }
            MemberVisibility::Protected => {
                self.is_protected_visible(declaring_class_id, scope_class)
            }
        }
    }

    /// The pending call of a method.
    pub(super) fn make_method_call(
        &self,
        runtime_method: &RuntimeMethod,
        this_object: Option<ObjectHandle>,
        called_class: Rc<RuntimeClass>,
        positional_items: Vec<PhpValue>,
    ) -> PendingCall {
        let call_target = runtime_method.get_call_target();
        // A built-in method shows as `Class::method` in messages.
        let display_name = match call_target {
            CallTarget::Builtin(_) => format!(
                "{}::{}",
                get_display_class_name(&runtime_method.declaring_class_name),
                runtime_method.method_name.convert_to_lossy_text()
            )
            .into(),
            _ => runtime_method.method_name.clone(),
        };
        PendingCall {
            call_target,
            display_name,
            positional_items,
            named_items: Vec::new(),
            method_context: Some(MethodContext {
                this_object,
                scope_class: self.class_items[runtime_method.declaring_class_id as usize].clone(),
                static_class: called_class,
                static_scope_id: runtime_method.static_scope_id,
                hook_property_name: runtime_method.hooked_property_name.clone(),
            }),
            magic_name: None,
            captured_items: Vec::new(),
            function_label: None,
        }
    }

    /// [`Self::find_property_slot`], with the notice for a static
    /// property used as `$o->p` (unless `is_silent`, as in `isset()`).
    fn locate_property(
        &mut self,
        object_class: &Rc<RuntimeClass>,
        property_name: &PhpString,
        scope_class: Option<&Rc<RuntimeClass>>,
        is_silent: bool,
    ) -> PropertySlot {
        let property_slot =
            self.find_property_slot(object_class, property_name.get_byte_slice(), scope_class);
        if matches!(property_slot, PropertySlot::StaticAsDynamic) && !is_silent {
            self.diagnostic_items.push(RuntimeDiagnostic {
                diagnostic_level: DiagnosticLevel::Notice,
                diagnostic_message: format!(
                    "Accessing static property {}::${} as non static",
                    object_class.get_name_text(),
                    property_name.convert_to_lossy_text()
                ),
            });
        }
        property_slot
    }

    /// Where a property access lands, with PHP's visibility rules
    /// (php-src's `zend_get_property_offset`).
    fn find_property_slot(
        &self,
        object_class: &Rc<RuntimeClass>,
        property_name: &[u8],
        scope_class: Option<&Rc<RuntimeClass>>,
    ) -> PropertySlot {
        if let Some(scope_class) = scope_class
            && scope_class.class_id != object_class.class_id
            && object_class.is_subclass_of(scope_class)
            && let Some(scope_property) = scope_class.property_map.get(property_name)
            && scope_property.visibility == MemberVisibility::Private
            && scope_property.declaring_class_id == scope_class.class_id
        {
            return PropertySlot::Declared(scope_property.clone());
        }
        let Some(runtime_property) = object_class.property_map.get(property_name) else {
            return match object_class.static_property_map.get(property_name) {
                Some(static_property)
                    if !self.is_member_visible(
                        static_property.visibility,
                        static_property.declaring_class_id,
                        scope_class,
                    ) =>
                {
                    PropertySlot::Inaccessible(static_property.visibility)
                }
                Some(_) => PropertySlot::StaticAsDynamic,
                None => PropertySlot::Dynamic,
            };
        };
        match runtime_property.visibility {
            MemberVisibility::Public => PropertySlot::Declared(runtime_property.clone()),
            MemberVisibility::Private => {
                if scope_class.is_some_and(|scope_class| {
                    scope_class.class_id == runtime_property.declaring_class_id
                }) {
                    PropertySlot::Declared(runtime_property.clone())
                } else if runtime_property.declaring_class_id != object_class.class_id {
                    // A parent's private property is invisible here.
                    PropertySlot::Dynamic
                } else {
                    PropertySlot::Inaccessible(MemberVisibility::Private)
                }
            }
            MemberVisibility::Protected => {
                if self.is_protected_visible(runtime_property.root_class_id, scope_class) {
                    PropertySlot::Declared(runtime_property.clone())
                } else {
                    PropertySlot::Inaccessible(MemberVisibility::Protected)
                }
            }
        }
    }

    fn resolve_property_root(
        &mut self,
        current_frame: &mut CallFrame,
        object_value: &PhpValue,
        property_name: &PhpString,
        root_purpose: RootPurpose,
        has_dimension: bool,
        line_number: u32,
    ) -> Result<ResolvedRoot, RaisedError> {
        let PhpValue::Object(object_handle) = object_value.resolve_reference() else {
            if root_purpose == RootPurpose::Unset {
                return Ok(ResolvedRoot::Missing);
            }
            let action_word = match root_purpose {
                RootPurpose::AssignOperation if !has_dimension => "assign",
                RootPurpose::Increment if !has_dimension => "increment/decrement",
                _ => "modify",
            };
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Attempt to {action_word} property \"{}\" on {}",
                    property_name.convert_to_lossy_text(),
                    describe_value_type(object_value)
                ),
            )
            .into());
        };
        // A property an internal class computes has no slot to work on
        // (php-src's `get_property_ptr_ptr` gives NULL): a change as a
        // whole reads and writes it, anything deeper works on a copy.
        // A class with its own `get_property_ptr_ptr` gives a temporary to
        // work on (SimpleXML creates the missing element), and reads the
        // property for `unset($o->p[...])` too.
        let property_handler = nphp_ext_api::find_property_handler(&object_handle);
        if let Some(fetch_pointer) =
            property_handler.and_then(|property_handler| property_handler.fetch_property_pointer)
            && let Some(hook_result) = self
                .run_property_hook(Some(current_frame), |native_context| {
                    fetch_pointer(native_context, &object_handle, property_name)
                })
        {
            return Ok(ResolvedRoot::Detached(hook_result?));
        }
        if let Some(property_handler) = property_handler
            && (root_purpose != RootPurpose::Unset
                || property_handler.fetch_property_pointer.is_some())
            && let Some(hook_result) =
                self.run_property_hook(Some(current_frame), |native_context| {
                    (property_handler.read_property)(native_context, &object_handle, property_name)
                })
        {
            let property_value = hook_result?;
            if !has_dimension
                && matches!(
                    root_purpose,
                    RootPurpose::AssignOperation | RootPurpose::Increment
                )
            {
                return Ok(ResolvedRoot::Magic(object_handle, property_name.clone()));
            }
            return Ok(ResolvedRoot::Detached(property_value));
        }
        let object_class = self.get_object_class(&object_handle);
        check_enum_write(&object_class, &object_handle, property_name, "modify")?;
        check_payload_write(&object_handle, &object_class, property_name, false)?;
        let property_slot = self.locate_property(
            &object_class,
            property_name,
            current_frame.scope_class.as_ref(),
            false,
        );
        if find_active_hook(&property_slot, current_frame, &object_handle).is_some() {
            if !has_dimension
                && matches!(
                    root_purpose,
                    RootPurpose::AssignOperation | RootPurpose::Increment
                )
            {
                return Ok(ResolvedRoot::Magic(object_handle, property_name.clone()));
            }
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Indirect modification of {}::${} is not allowed",
                    object_class.get_name_text(),
                    property_name.convert_to_lossy_text()
                ),
            )
            .into());
        }
        if object_handle.is_lazy()
            && let Some(target_object) = self.redirect_lazy_access(
                current_frame,
                &object_handle,
                get_slot_key(&property_slot, property_name).as_ref(),
            )?
        {
            return self.resolve_property_root(
                current_frame,
                &PhpValue::Object(target_object),
                property_name,
                root_purpose,
                has_dimension,
                line_number,
            );
        }
        if let PropertySlot::Declared(runtime_property) = &property_slot {
            if (root_purpose != RootPurpose::Unset || has_dimension)
                && let Some(readonly_error) =
                    self.check_readonly_path(runtime_property, &object_handle, has_dimension)
            {
                return Err(readonly_error);
            }
            // `.=` and `++` on a typed or restricted property: read, then
            // write through the checks.
            if !has_dimension
                && matches!(
                    root_purpose,
                    RootPurpose::AssignOperation | RootPurpose::Increment
                )
                && (runtime_property.property_type.is_some()
                    || runtime_property.set_visibility.is_some())
            {
                return Ok(ResolvedRoot::Magic(object_handle, property_name.clone()));
            }
        }
        let table_key = get_slot_key(&property_slot, property_name);
        if let Some(table_key) = &table_key
            && let Some(property_value) = object_handle.read_property(table_key)
        {
            if has_dimension
                && root_purpose != RootPurpose::Unset
                && let PropertySlot::Declared(runtime_property) = &property_slot
            {
                let declaring_class =
                    self.class_items[runtime_property.declaring_class_id as usize].clone();
                let auto_init_result = self.check_array_auto_init(
                    runtime_property.property_type.as_ref(),
                    &property_value,
                    &super::type_operation::TypeScope {
                        self_class: Some(declaring_class),
                        static_class: Some(object_class.clone()),
                    },
                    &runtime_property.declaring_class_name,
                    property_name.get_byte_slice(),
                );
                if let Err(raised_error) = auto_init_result {
                    property_value.drop_engine_copy();
                    return Err(raised_error);
                }
            }
            let is_uninitialized = matches!(property_value, PhpValue::Uninitialized);
            property_value.drop_engine_copy();
            if is_uninitialized {
                if !has_dimension
                    && root_purpose != RootPurpose::BindReference
                    && let PropertySlot::Declared(runtime_property) = &property_slot
                {
                    // `$r = &$o->p` starts a nullable property as null.
                    let allows_null = runtime_property
                        .property_type
                        .as_ref()
                        .is_none_or(|type_decl| type_decl.allows_null());
                    if root_purpose != RootPurpose::Modify || !allows_null {
                        if root_purpose == RootPurpose::Modify {
                            return Err(ThrownError::create_error(
                                "Error",
                                format!(
                                    "Cannot access uninitialized non-nullable property {}::${} by reference",
                                    get_display_class_name(
                                        &runtime_property.declaring_class_name
                                    ),
                                    property_name.convert_to_lossy_text()
                                ),
                            )
                            .into());
                        }
                        return Err(Self::make_uninitialized_error(runtime_property));
                    }
                }
                // `$o->list[] = 1` starts the array.
                store_property_value(&object_handle, table_key.clone(), PhpValue::Null);
            }
            return Ok(ResolvedRoot::Table(object_handle, table_key.clone()));
        }
        if let Some(get_method) = object_class.magic_method_set.get_method.clone()
            && !self.is_magic_guarded(&object_handle, MagicGuardKind::Get, property_name)
        {
            if !has_dimension
                && matches!(
                    root_purpose,
                    RootPurpose::AssignOperation | RootPurpose::Increment
                )
            {
                return Ok(ResolvedRoot::Magic(object_handle, property_name.clone()));
            }
            let magic_value = self.call_magic_method(
                current_frame,
                &object_handle,
                &get_method,
                Some((MagicGuardKind::Get, property_name.clone())),
                vec![PhpValue::String(property_name.clone())],
                line_number,
            )?;
            if !matches!(magic_value, PhpValue::Object(_) | PhpValue::Reference(_)) {
                self.diagnostic_items.push(RuntimeDiagnostic {
                    diagnostic_level: DiagnosticLevel::Notice,
                    diagnostic_message: format!(
                        "Indirect modification of overloaded property {}::${} has no effect",
                        object_class.get_name_text(),
                        property_name.convert_to_lossy_text()
                    ),
                });
            }
            return Ok(ResolvedRoot::Detached(magic_value));
        }
        if !matches!(property_slot, PropertySlot::Inaccessible(_))
            && let Some(target_object) =
                self.redirect_missing_access(current_frame, &object_handle)?
        {
            return self.resolve_property_root(
                current_frame,
                &PhpValue::Object(target_object),
                property_name,
                root_purpose,
                has_dimension,
                line_number,
            );
        }
        let Some(table_key) = table_key else {
            let PropertySlot::Inaccessible(visibility) = property_slot else {
                unreachable!("only inaccessible properties have no key");
            };
            return Err(make_inaccessible_error(
                visibility,
                &object_class,
                property_name,
            ));
        };
        if root_purpose == RootPurpose::Unset {
            return Ok(ResolvedRoot::Missing);
        }
        if !matches!(property_slot, PropertySlot::Declared(_)) {
            self.report_dynamic_property(&object_class, property_name)?;
        }
        object_handle.update_property_table(|property_table| {
            property_table.set_value(ArrayKey::String(table_key.clone()), PhpValue::Null);
        });
        if !has_dimension
            && matches!(
                root_purpose,
                RootPurpose::AssignOperation | RootPurpose::Increment
            )
        {
            self.diagnostic_items
                .push(RuntimeDiagnostic::create_warning(format!(
                    "Undefined property: {}::${}",
                    object_class.get_name_text(),
                    property_name.convert_to_lossy_text()
                )));
        }
        Ok(ResolvedRoot::Table(object_handle, table_key))
    }

    /// "Creation of dynamic property A::$x is deprecated".
    /// A readonly class has none: "Cannot create dynamic property".
    pub(super) fn report_dynamic_property(
        &mut self,
        object_class: &RuntimeClass,
        property_name: &PhpString,
    ) -> Result<(), RaisedError> {
        if object_class.is_readonly {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Cannot create dynamic property {}::${}",
                    object_class.get_name_text(),
                    property_name.convert_to_lossy_text()
                ),
            )
            .into());
        }
        if object_class.allows_dynamic_properties {
            return Ok(());
        }
        self.diagnostic_items
            .push(RuntimeDiagnostic::create_deprecation(format!(
                "Creation of dynamic property {}::${} is deprecated",
                object_class.get_name_text(),
                property_name.convert_to_lossy_text()
            )));
        Ok(())
    }

    /// A static property, after the class is initialized and visibility
    /// checked.
    /// A static property, after the class is initialized and visibility
    /// checked. With `is_quiet` (`isset()`, `??`), a missing class or
    /// property gives `None` instead of an error.
    /// The value of a static property for a read (`Class::$p`): null when
    /// a quiet read (`isset()`, `??`) finds nothing.
    fn read_static_property_value(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        class_reference: &ClassReference,
        property_name: &[u8],
        fetch_mode: FetchMode,
        line_number: u32,
    ) -> Result<PhpValue, RaisedError> {
        let is_quiet = fetch_mode == FetchMode::Quiet;
        Ok(
            match self.find_static_property(
                compiled_function,
                current_frame,
                class_reference,
                property_name,
                is_quiet,
                line_number,
            )? {
                Some(static_property) => {
                    let property_value = static_property.value_cell.borrow().get_value();
                    if matches!(property_value, PhpValue::Uninitialized) {
                        if is_quiet {
                            PhpValue::Null
                        } else {
                            return Err(Self::make_static_uninitialized_error(
                                &static_property,
                                property_name,
                            ));
                        }
                    } else {
                        property_value
                    }
                }
                None => PhpValue::Null,
            },
        )
    }

    fn find_static_property(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        class_reference: &ClassReference,
        property_name: &[u8],
        is_quiet: bool,
        line_number: u32,
    ) -> Result<Option<Rc<RuntimeStaticProperty>>, RaisedError> {
        let runtime_class = match class_reference {
            ClassReference::Named(name_index) if is_quiet => {
                match self.find_class(read_constant_name(compiled_function, *name_index)) {
                    Some(runtime_class) => runtime_class,
                    None => return Ok(None),
                }
            }
            ClassReference::Dynamic(class_operand) if is_quiet => {
                match self.read_operand(compiled_function, current_frame, *class_operand) {
                    PhpValue::String(class_name) => {
                        match self.find_class(class_name.get_byte_slice()) {
                            Some(runtime_class) => runtime_class,
                            None => return Ok(None),
                        }
                    }
                    PhpValue::Object(object_handle) => self.get_object_class(&object_handle),
                    _ => {
                        return Err(ThrownError::create_error(
                            "Error",
                            "Class name must be a valid object or a string",
                        )
                        .into());
                    }
                }
            }
            _ => self.resolve_class_reference(compiled_function, current_frame, class_reference)?,
        };
        self.ensure_class_initialized(current_frame, &runtime_class, line_number)?;
        let property_text = String::from_utf8_lossy(property_name).into_owned();
        if runtime_class.class_flavor == ClassFlavor::Trait
            && runtime_class
                .static_property_map
                .contains_key(property_name)
        {
            self.diagnostic_items.push(RuntimeDiagnostic::create_deprecation(format!(
                "Accessing static trait property {}::${property_text} is deprecated, it should only be accessed on a class using the trait",
                runtime_class.get_name_text()
            )));
        }
        let Some(static_property) = runtime_class.static_property_map.get(property_name) else {
            if is_quiet {
                return Ok(None);
            }
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Access to undeclared static property {}::${property_text}",
                    runtime_class.get_name_text()
                ),
            )
            .into());
        };
        if !self.is_member_visible(
            static_property.visibility,
            static_property.declaring_class_id,
            current_frame.scope_class.as_ref(),
        ) {
            if is_quiet {
                return Ok(None);
            }
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Cannot access {} property {}::${property_text}",
                    get_visibility_word(static_property.visibility),
                    runtime_class.get_name_text()
                ),
            )
            .into());
        }
        Ok(Some(static_property.clone()))
    }

    /// The value of a class constant, computed the first time.
    pub(super) fn read_class_constant(
        &mut self,
        current_frame: &mut CallFrame,
        runtime_class: &Rc<RuntimeClass>,
        constant_name: &[u8],
        reference_text: &str,
        line_number: u32,
    ) -> Result<PhpValue, RaisedError> {
        let constant_text = String::from_utf8_lossy(constant_name).into_owned();
        if runtime_class.class_flavor == ClassFlavor::Trait {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Cannot access trait constant {}::{constant_text} directly",
                    runtime_class.get_name_text()
                ),
            )
            .into());
        }
        let Some(runtime_constant) = runtime_class.constant_map.get(constant_name).cloned() else {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Undefined constant {}::{constant_text}",
                    runtime_class.get_name_text()
                ),
            )
            .into());
        };
        if let Some(deprecation_note) = &runtime_constant.deprecation_note
            && !self.is_reflection_read
        {
            let kind_word = if runtime_constant.is_enum_case {
                "Enum case"
            } else {
                "Constant"
            };
            self.diagnostic_items.push(RuntimeDiagnostic {
                diagnostic_level: nphp_runtime::DiagnosticLevel::UserDeprecated,
                diagnostic_message: format!(
                    "{kind_word} {}::{constant_text} is deprecated{}",
                    get_display_class_name(&runtime_constant.declaring_class_name),
                    super::format_deprecation_suffix(deprecation_note)
                ),
            });
        }
        if !self.is_member_visible(
            runtime_constant.visibility,
            runtime_constant.declaring_class_id,
            current_frame.scope_class.as_ref(),
        ) {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Cannot access {} constant {}::{constant_text}",
                    get_visibility_word(runtime_constant.visibility),
                    runtime_class.get_name_text()
                ),
            )
            .into());
        }
        // A backed enum's constants are all computed at once, a pure
        // enum's cases one by one, as in PHP.
        if runtime_class.class_flavor == ClassFlavor::Enum {
            self.ensure_enum_cases(Some(&mut *current_frame), runtime_class, line_number)?;
        }
        if runtime_constant.is_enum_case {
            let enum_class = self.class_items[runtime_constant.declaring_class_id as usize].clone();
            self.ensure_enum_case(
                Some(&mut *current_frame),
                &enum_class,
                constant_name,
                line_number,
            )?;
        }
        let current_state = std::mem::replace(
            &mut *runtime_constant.value_state.borrow_mut(),
            ConstantState::Computing,
        );
        match current_state {
            ConstantState::Ready(constant_value) => {
                *runtime_constant.value_state.borrow_mut() =
                    ConstantState::Ready(constant_value.clone());
                Ok(constant_value)
            }
            ConstantState::Computing => Err(ThrownError::create_error(
                "Error",
                format!(
                    "Cannot declare self-referencing constant {reference_text}::{constant_text}"
                ),
            )
            .into()),
            ConstantState::Pending => {
                let declaring_class =
                    self.class_items[runtime_constant.declaring_class_id as usize].clone();
                let compute_result = match &runtime_constant.initializer_handle {
                    Some(initializer_handle) => self.run_initializer(
                        current_frame,
                        initializer_handle,
                        declaring_class,
                        line_number,
                    ),
                    None => Ok(PhpValue::Null),
                };
                // A typed constant's value must fit its type (strictly).
                let compute_result = match (compute_result, &runtime_constant.constant_type) {
                    (Ok(constant_value), Some(constant_type)) => {
                        let type_scope = super::type_operation::TypeScope {
                            self_class: Some(
                                self.class_items[runtime_constant.declaring_class_id as usize]
                                    .clone(),
                            ),
                            static_class: Some(
                                self.class_items[runtime_constant.declaring_class_id as usize]
                                    .clone(),
                            ),
                        };
                        match self.coerce_to_type(
                            Some(current_frame),
                            constant_type,
                            constant_value.resolve_reference(),
                            &type_scope,
                            true,
                        )? {
                            Some(constant_value) => Ok(constant_value),
                            None => Err(ThrownError::create_error(
                                "TypeError",
                                format!(
                                    "Cannot assign {} to class constant {}::{} of type {}",
                                    describe_value_type(&constant_value),
                                    get_display_class_name(&runtime_constant.declaring_class_name),
                                    runtime_constant.constant_name.convert_to_lossy_text(),
                                    self.format_type_text(constant_type, &type_scope)
                                ),
                            )
                            .into()),
                        }
                    }
                    (compute_result, _) => compute_result,
                };
                let next_state = match &compute_result {
                    Ok(constant_value) => ConstantState::Ready(constant_value.clone()),
                    Err(_) => ConstantState::Pending,
                };
                *runtime_constant.value_state.borrow_mut() = next_state;
                compute_result
            }
        }
    }

    /// Creates an enum case's object the first time the case is used, as
    /// php-src evaluates the case's constant (`ZEND_AST_CONST_ENUM_INIT`):
    /// each case when it is first used, so objects get PHP's ids. The
    /// object has `name`, and `value` (computed now) for a backed enum.
    pub(super) fn ensure_enum_case(
        &mut self,
        parked_frame: Option<&mut CallFrame>,
        enum_class: &Rc<RuntimeClass>,
        case_name: &[u8],
        line_number: u32,
    ) -> Result<(), RaisedError> {
        let Some(runtime_constant) = enum_class.constant_map.get(case_name).cloned() else {
            return Ok(());
        };
        if !matches!(
            *runtime_constant.value_state.borrow(),
            ConstantState::Pending
        ) {
            return Ok(());
        }
        let backing_value = match &runtime_constant.initializer_handle {
            Some(initializer_handle) => {
                // Reading the case in its own backing value is a
                // self-reference.
                *runtime_constant.value_state.borrow_mut() = ConstantState::Computing;
                let compute_result = self.run_nested_call(
                    parked_frame,
                    make_initializer_call(initializer_handle, enum_class.clone()),
                    line_number,
                );
                *runtime_constant.value_state.borrow_mut() = ConstantState::Pending;
                Some(compute_result?)
            }
            None => None,
        };
        let case_object = ObjectHandle::create_object(enum_class.class_name.clone(), false);
        case_object.mark_uncomparable();
        case_object.update_property_table(|property_table| {
            property_table.set_value(
                ArrayKey::String(PhpString::from("name")),
                PhpValue::String(PhpString::from(case_name)),
            );
            if let Some(backing_value) = backing_value {
                property_table.set_value(ArrayKey::String(PhpString::from("value")), backing_value);
            }
        });
        *runtime_constant.value_state.borrow_mut() =
            ConstantState::Ready(PhpValue::Object(case_object));
        Ok(())
    }

    /// A backed enum's first constant read, `from()` or `tryFrom()`
    /// creates every case, in order, then checks the backing values
    /// (php-src's `zend_update_class_constants()` and
    /// `zend_enum_build_backed_enum_table()`): each must have the enum's
    /// type and be unique. A failed check is made again next time.
    pub(super) fn ensure_enum_cases(
        &mut self,
        mut parked_frame: Option<&mut CallFrame>,
        enum_class: &Rc<RuntimeClass>,
        line_number: u32,
    ) -> Result<(), RaisedError> {
        let Some(enum_backing) = enum_class.enum_backing else {
            return Ok(());
        };
        if enum_class.case_table_state.get() != CaseTableState::Pending {
            return Ok(());
        }
        enum_class.case_table_state.set(CaseTableState::Building);
        for case_name in &enum_class.enum_case_items {
            if let Err(raised_error) = self.ensure_enum_case(
                parked_frame.as_deref_mut(),
                enum_class,
                case_name,
                line_number,
            ) {
                enum_class.case_table_state.set(CaseTableState::Pending);
                return Err(raised_error);
            }
        }
        enum_class.case_table_state.set(CaseTableState::Pending);
        let enum_text = enum_class.get_name_text();
        let mut seen_value_items: Vec<(PhpValue, &[u8])> = Vec::new();
        for case_name in &enum_class.enum_case_items {
            let backing_value = match &*enum_class.constant_map[case_name].value_state.borrow() {
                ConstantState::Ready(PhpValue::Object(case_object)) => case_object
                    .read_property(&PhpString::from("value"))
                    .unwrap_or_default(),
                _ => PhpValue::Null,
            };
            let (is_matching, backing_word) = match enum_backing {
                EnumBacking::Int => (matches!(backing_value, PhpValue::Int(_)), "int"),
                EnumBacking::String => (matches!(backing_value, PhpValue::String(_)), "string"),
            };
            if !is_matching {
                return Err(ThrownError::create_error(
                    "TypeError",
                    format!(
                        "Enum case type {} does not match enum backing type {backing_word}",
                        backing_value.get_type_name()
                    ),
                )
                .into());
            }
            if let Some((_, other_case)) = seen_value_items
                .iter()
                .find(|(seen_value, _)| is_same_backing_value(seen_value, &backing_value))
            {
                return Err(ThrownError::create_error(
                    "Error",
                    format!(
                        "Duplicate value in enum {enum_text} for cases {} and {}",
                        String::from_utf8_lossy(other_case),
                        String::from_utf8_lossy(case_name)
                    ),
                )
                .into());
            }
            seen_value_items.push((backing_value, case_name));
        }
        enum_class.case_table_state.set(CaseTableState::Built);
        Ok(())
    }

    /// An enum's built-in `cases()`, `from()` and `tryFrom()`.
    pub(super) fn call_enum_builtin(
        &mut self,
        builtin_function: BuiltinFunction,
        pending_call: &PendingCall,
        trace_entry: TraceEntry,
        mut caller_frame: Option<&mut CallFrame>,
        call_line: u32,
    ) -> Result<PhpValue, RaisedError> {
        let enum_class = pending_call
            .method_context
            .as_ref()
            .expect("an enum method has a class")
            .static_class
            .clone();
        let read_case =
            |case_name: &Vec<u8>| match &*enum_class.constant_map[case_name].value_state.borrow() {
                ConstantState::Ready(case_value) => case_value.clone(),
                _ => PhpValue::Null,
            };
        let make_raised = |raised_error: RaisedError| match raised_error.thrown_object {
            Some(_) => raised_error,
            None => RaisedError {
                builtin_trace_entry: Some(Box::new(trace_entry.clone())),
                ..raised_error
            },
        };
        let function_label =
            String::from_utf8_lossy(pending_call.display_name.get_byte_slice()).into_owned();
        let make_error = |class_name: &'static str, error_message: String| RaisedError {
            thrown_error: ThrownError::create_error(class_name, error_message),
            is_fatal_error: false,
            builtin_trace_entry: Some(Box::new(trace_entry.clone())),
            stop_reason: None,
            thrown_object: None,
        };
        let mut argument_items = pending_call.positional_items.clone();
        for (argument_name, argument_value) in &pending_call.named_items {
            if &**argument_name == b"value" && argument_items.is_empty() {
                argument_items.push(argument_value.clone());
            } else {
                return Err(make_error(
                    "Error",
                    format!(
                        "Unknown named parameter ${}",
                        String::from_utf8_lossy(argument_name)
                    ),
                ));
            }
        }
        if builtin_function == BuiltinFunction::EnumCases {
            if !argument_items.is_empty() {
                return Err(make_error(
                    "ArgumentCountError",
                    format!(
                        "{function_label}() expects exactly 0 arguments, {} given",
                        argument_items.len()
                    ),
                ));
            }
            let mut case_array = PhpArray::create_empty();
            for case_name in &enum_class.enum_case_items {
                self.ensure_enum_case(
                    caller_frame.as_deref_mut(),
                    &enum_class,
                    case_name,
                    call_line,
                )
                .map_err(make_raised)?;
                let _ = case_array.push_value(read_case(case_name));
            }
            return Ok(PhpValue::Array(case_array));
        }
        if argument_items.len() != 1 {
            return Err(make_error(
                "ArgumentCountError",
                format!(
                    "{function_label}() expects exactly 1 argument, {} given",
                    argument_items.len()
                ),
            ));
        }
        let enum_backing = enum_class
            .enum_backing
            .expect("only backed enums have from()");
        let mut argument_value = argument_items[0].resolve_reference();
        if matches!(argument_value, PhpValue::Null) {
            self.diagnostic_items
                .push(RuntimeDiagnostic::create_deprecation(format!(
                    "{function_label}(): Passing null to parameter #1 ($value) of type string|int is deprecated"
                )));
            argument_value = match enum_backing {
                EnumBacking::Int => PhpValue::Int(0),
                EnumBacking::String => PhpValue::String(PhpString::create_empty()),
            };
        }
        let type_word = match enum_backing {
            EnumBacking::Int => "int",
            EnumBacking::String => "string",
        };
        let make_type_error = |given_value: &PhpValue| {
            make_error(
                "TypeError",
                format!(
                    "{function_label}(): Argument #1 ($value) must be of type {type_word}, {} given",
                    given_value.get_type_name()
                ),
            )
        };
        let wanted_value = match (enum_backing, &argument_value) {
            (EnumBacking::Int, PhpValue::Int(_)) | (EnumBacking::String, PhpValue::String(_)) => {
                argument_value.clone()
            }
            (EnumBacking::Int, PhpValue::Bool(bool_value)) => PhpValue::Int(i64::from(*bool_value)),
            (EnumBacking::Int, PhpValue::Float(float_value))
                if float_value.fract() == 0.0 && float_value.abs() < 9.2e18 =>
            {
                PhpValue::Int(*float_value as i64)
            }
            (EnumBacking::Int, PhpValue::String(string_value)) => {
                match parse_numeric_string(string_value.get_byte_slice(), false) {
                    Some(numeric_parse) => match numeric_parse.numeric_value {
                        NumericValue::Int(int_value) => PhpValue::Int(int_value),
                        NumericValue::Float(float_value) if float_value.fract() == 0.0 => {
                            PhpValue::Int(float_value as i64)
                        }
                        NumericValue::Float(_) => return Err(make_type_error(&argument_value)),
                    },
                    None => return Err(make_type_error(&argument_value)),
                }
            }
            (EnumBacking::String, PhpValue::Int(_) | PhpValue::Float(_) | PhpValue::Bool(_)) => {
                PhpValue::String(convert_operand_to_string(
                    &argument_value,
                    &self.runtime_setting,
                    &mut self.diagnostic_items,
                )?)
            }
            _ => return Err(make_type_error(&argument_value)),
        };
        self.ensure_enum_cases(caller_frame, &enum_class, call_line)
            .map_err(make_raised)?;
        for case_name in &enum_class.enum_case_items {
            let case_value = read_case(case_name);
            if let PhpValue::Object(case_object) = &case_value
                && let Some(backing_value) = case_object.read_property(&PhpString::from("value"))
                && is_same_backing_value(&backing_value, &wanted_value)
            {
                return Ok(case_value);
            }
        }
        if builtin_function == BuiltinFunction::EnumTryFrom {
            return Ok(PhpValue::Null);
        }
        let value_text = match &wanted_value {
            PhpValue::String(string_value) => {
                format!("\"{}\"", string_value.convert_to_lossy_text())
            }
            other_value => self.format_trace_value(other_value),
        };
        Err(make_error(
            "ValueError",
            format!(
                "{value_text} is not a valid backing value for enum {}",
                enum_class.get_name_text()
            ),
        ))
    }

    /// Computes a class's property defaults the first time it is used
    /// (php-src's `zend_update_class_constants`).
    pub(super) fn ensure_class_initialized(
        &mut self,
        current_frame: &mut CallFrame,
        runtime_class: &Rc<RuntimeClass>,
        line_number: u32,
    ) -> Result<(), RaisedError> {
        if runtime_class.is_initialized.get() {
            return Ok(());
        }
        let parent_table = match &runtime_class.parent_class {
            Some(parent_class) => {
                self.ensure_class_initialized(current_frame, parent_class, line_number)?;
                parent_class.default_table.borrow().clone()
            }
            None => None,
        };
        let mut own_static_items: Vec<Rc<RuntimeStaticProperty>> = runtime_class
            .static_property_map
            .values()
            .filter(|static_property| {
                static_property.declaring_class_id == runtime_class.class_id
                    && static_property.initializer_handle.is_some()
            })
            .cloned()
            .collect();
        own_static_items.sort_by_key(|static_property| {
            static_property
                .initializer_handle
                .as_ref()
                .and_then(|initializer_handle| initializer_handle.function_index)
        });
        for static_property in own_static_items {
            let initializer_handle = static_property
                .initializer_handle
                .clone()
                .expect("filtered above");
            let initial_value = self.run_initializer(
                current_frame,
                &initializer_handle,
                runtime_class.clone(),
                line_number,
            )?;
            static_property.value_cell.borrow().set_value(initial_value);
        }
        let mut default_table = PhpArray::create_empty();
        for runtime_property in runtime_class.layout_items.clone() {
            let table_key = ArrayKey::String(runtime_property.table_key.clone());
            let inherited_value = if runtime_property.declaring_class_id != runtime_class.class_id {
                parent_table
                    .as_ref()
                    .and_then(|parent_table| parent_table.get_value(&table_key).cloned())
            } else {
                None
            };
            let default_value = match (inherited_value, &runtime_property.initializer_handle) {
                (Some(inherited_value), _) => inherited_value,
                // A typed property without a default starts uninitialized.
                (None, None) if runtime_property.property_type.is_some() => PhpValue::Uninitialized,
                (None, Some(initializer_handle)) => {
                    let declaring_class =
                        self.class_items[runtime_property.declaring_class_id as usize].clone();
                    self.run_initializer(
                        current_frame,
                        initializer_handle,
                        declaring_class,
                        line_number,
                    )?
                }
                (None, None) => PhpValue::Null,
            };
            default_table.set_value(table_key, default_value);
        }
        *runtime_class.default_table.borrow_mut() = Some(default_table);
        runtime_class.is_initialized.set(true);
        Ok(())
    }

    /// Runs a class constant's or property default's initializer.
    pub(super) fn run_initializer(
        &mut self,
        current_frame: &mut CallFrame,
        initializer_handle: &FunctionHandle,
        scope_class: Rc<RuntimeClass>,
        line_number: u32,
    ) -> Result<PhpValue, RaisedError> {
        let pending_call = make_initializer_call(initializer_handle, scope_class);
        self.run_nested_call(Some(current_frame), pending_call, line_number)
    }

    /// `new Class`: the object with its default properties.
    pub(super) fn instantiate_class(
        &mut self,
        current_frame: &mut CallFrame,
        runtime_class: &Rc<RuntimeClass>,
        line_number: u32,
    ) -> Result<ObjectHandle, RaisedError> {
        Self::check_instantiable(runtime_class)?;
        self.ensure_class_initialized(current_frame, runtime_class, line_number)?;
        // A fiber is unwound when it is destroyed.
        let object_handle = ObjectHandle::create_object(
            runtime_class.class_name.clone(),
            runtime_class.magic_method_set.destructor_method.is_some()
                || runtime_class.lower_name == b"fiber",
        );
        if let Some(default_table) = runtime_class.default_table.borrow().as_ref()
            && default_table.get_length() > 0
        {
            let default_table = default_table.clone();
            object_handle.update_property_table(|property_table| *property_table = default_table);
        }
        if runtime_class.ancestor_name_set.contains(&b"throwable"[..]) {
            self.fill_exception_origin(&object_handle, current_frame, line_number, None);
        }
        self.attach_native_payload(runtime_class, &object_handle);
        Ok(object_handle)
    }

    /// "Cannot instantiate abstract class A" (and interfaces, traits,
    /// enums, `Closure`).
    pub(super) fn check_instantiable(runtime_class: &RuntimeClass) -> Result<(), RaisedError> {
        if runtime_class.lower_name == b"closure" {
            return Err(ThrownError::create_error(
                "Error",
                "Instantiation of class Closure is not allowed",
            )
            .into());
        }
        if runtime_class.class_flavor != ClassFlavor::Class {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Cannot instantiate {} {}",
                    get_flavor_word(runtime_class.class_flavor),
                    runtime_class.get_name_text()
                ),
            )
            .into());
        }
        if runtime_class.is_abstract {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Cannot instantiate abstract class {}",
                    runtime_class.get_name_text()
                ),
            )
            .into());
        }
        Ok(())
    }

    /// `clone $object`: a shallow copy, then `__clone` on the copy.
    fn clone_object(
        &mut self,
        current_frame: &mut CallFrame,
        object_handle: &ObjectHandle,
        line_number: u32,
    ) -> Result<ObjectHandle, RaisedError> {
        if let Some(closure_copy) = self.clone_closure(object_handle) {
            return Ok(closure_copy);
        }
        // A lazy object is initialized first; a proxy's copy is a new proxy
        // of a copy of its instance (its own `__clone()` doesn't run).
        if object_handle.is_lazy() {
            let instance_object =
                self.initialize_lazy_object(Some(current_frame), object_handle)?;
            if !instance_object.is_same_object(object_handle) {
                let object_class = self.get_object_class(object_handle);
                let instance_copy =
                    self.clone_object(current_frame, &instance_object, line_number)?;
                let proxy_copy = ObjectHandle::create_object(
                    object_class.class_name.clone(),
                    object_class.magic_method_set.destructor_method.is_some(),
                );
                proxy_copy.set_lazy_state(Some(nphp_runtime::LazyState::InitializedProxy(
                    instance_copy,
                )));
                return Ok(proxy_copy);
            }
        }
        let object_class = self.get_object_class(object_handle);
        // php-src checks for a missing `clone` handler before `__clone()`'s
        // visibility.
        if object_class.class_flavor == ClassFlavor::Enum
            || object_class.ancestor_name_set.contains(&b"throwable"[..])
            || object_handle
                .get_native_payload()
                .is_some_and(|native_payload| native_payload.is_uncloneable())
        {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Trying to clone an uncloneable object of class {}",
                    object_class.get_name_text()
                ),
            )
            .into());
        }
        let clone_method = object_class.magic_method_set.clone_method.clone();
        if let Some(clone_method) = &clone_method
            && !self.is_method_visible(clone_method, current_frame.scope_class.as_ref())
        {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Call to {} {}::__clone() from {}",
                    get_visibility_word(clone_method.visibility),
                    clone_method.declaring_class_name.convert_to_lossy_text(),
                    describe_scope(current_frame.scope_class.as_ref())
                ),
            )
            .into());
        }
        if let Some(clone_error) = object_handle
            .get_native_payload()
            .and_then(|native_payload| native_payload.describe_clone_error())
        {
            return Err(ThrownError::create_error("Error", clone_error).into());
        }
        if object_handle
            .get_native_payload()
            .is_some_and(|native_payload| native_payload.is_uncloneable())
        {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Trying to clone an uncloneable object of class {}",
                    object_handle.get_display_class_name()
                ),
            )
            .into());
        }
        let new_handle = ObjectHandle::create_object(
            object_class.class_name.clone(),
            object_class.magic_method_set.destructor_method.is_some(),
        );
        let property_table = object_handle.get_property_table();
        if property_table.get_length() > 0 {
            new_handle.update_property_table(|new_table| *new_table = property_table);
        }
        // An extension's object copies its Rust data, or starts afresh.
        if let Some(native_payload) = object_handle.get_native_payload() {
            match native_payload.clone_payload() {
                Some(cloned_payload) => new_handle.set_native_payload(cloned_payload),
                None => self.attach_native_payload(&object_class, &new_handle),
            }
        }
        if let Some(clone_method) = clone_method {
            // `__clone` may set the copy's readonly properties again.
            let object_id = new_handle.get_object_id();
            self.cloning_object_set.insert(object_id);
            let clone_result = self.call_magic_method(
                current_frame,
                &new_handle,
                &clone_method,
                None,
                Vec::new(),
                line_number,
            );
            self.cloning_object_set.remove(&object_id);
            clone_result?;
        }
        Ok(new_handle)
    }

    /// Calls a magic method on an object, with its guard set while it
    /// runs.
    fn call_magic_method(
        &mut self,
        current_frame: &mut CallFrame,
        object_handle: &ObjectHandle,
        runtime_method: &Rc<RuntimeMethod>,
        magic_guard: Option<(MagicGuardKind, PhpString)>,
        argument_items: Vec<PhpValue>,
        line_number: u32,
    ) -> Result<PhpValue, RaisedError> {
        let guard_key = magic_guard.map(|(guard_kind, property_name)| {
            (
                object_handle.get_object_id(),
                guard_kind,
                property_name.get_byte_slice().to_vec(),
            )
        });
        if let Some(guard_key) = &guard_key {
            self.magic_guard_set.insert(guard_key.clone());
        }
        let object_class = self.get_object_class(object_handle);
        let this_object = (!runtime_method.is_static).then(|| object_handle.clone());
        let pending_call =
            self.make_method_call(runtime_method, this_object, object_class, argument_items);
        let call_result = self.run_nested_call(Some(current_frame), pending_call, line_number);
        if let Some(guard_key) = &guard_key {
            self.magic_guard_set.remove(guard_key);
        }
        call_result
    }

    fn is_magic_guarded(
        &self,
        object_handle: &ObjectHandle,
        guard_kind: MagicGuardKind,
        property_name: &PhpString,
    ) -> bool {
        self.magic_guard_set.contains(&(
            object_handle.get_object_id(),
            guard_kind,
            property_name.get_byte_slice().to_vec(),
        ))
    }

    /// Runs `__destruct` on an object whose last handle went away.
    pub(super) fn call_destructor(
        &mut self,
        object_handle: &ObjectHandle,
    ) -> Result<(), RaisedError> {
        if Self::is_generator_object(object_handle) {
            return self.destroy_generator(object_handle);
        }
        if Self::is_fiber_object(object_handle) {
            return self.destroy_fiber(object_handle);
        }
        // A lazy object that was never initialized, or a proxy (its
        // instance has its own destructor), isn't destructed.
        if object_handle.is_lazy() {
            return Ok(());
        }
        let object_class = self.get_object_class(object_handle);
        let Some(destructor_method) = object_class.magic_method_set.destructor_method.clone()
        else {
            return Ok(());
        };
        let call_line = self.find_current_line();
        let pending_call = self.make_method_call(
            &destructor_method,
            Some(object_handle.clone()),
            object_class,
            Vec::new(),
        );
        self.run_nested_call(None, pending_call, call_line)?;
        Ok(())
    }

    /// The line the innermost frame is running, for calls the VM starts
    /// itself (destructors).
    pub(super) fn find_current_line(&self) -> u32 {
        self.frame_items.last().map_or(0, |call_frame| {
            let compiled_function = call_frame.function_handle.get_function();
            let instruction_index = call_frame
                .instruction_index
                .saturating_sub(1)
                .min(compiled_function.line_number_items.len().saturating_sub(1));
            compiled_function
                .line_number_items
                .get(instruction_index)
                .copied()
                .unwrap_or(0)
        })
    }

    /// The method name of a call, which must be a string.
    fn read_method_name(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &CallFrame,
        method_name: MemberNameOperand,
    ) -> Result<PhpString, RaisedError> {
        if let MemberNameOperand::Dynamic(name_operand) = method_name {
            let name_value = self.read_operand(compiled_function, current_frame, name_operand);
            let PhpValue::String(method_name) = name_value.resolve_reference() else {
                return Err(
                    ThrownError::create_error("Error", "Method name must be a string").into(),
                );
            };
            return Ok(method_name);
        }
        self.read_member_name(compiled_function, current_frame, method_name)
    }

    /// Throws an error raised outside the frame loop (in a destructor run
    /// between instructions) in the running function, when `can_catch`;
    /// at shutdown nothing catches it. Returns how the run stops when
    /// nothing catches it.
    pub(super) fn convert_raised_error(
        &mut self,
        raised_error: RaisedError,
        can_catch: bool,
    ) -> Option<RunStop> {
        if let Some(run_stop) = raised_error.stop_reason {
            return Some(*run_stop);
        }
        let error_line = self.find_current_line();
        let Some(top_frame) = self.frame_items.pop() else {
            return Some(RunStop::Thrown(format!(
                "PHP Fatal error:  Uncaught {}: {}",
                raised_error.thrown_error.class_name, raised_error.thrown_error.error_message
            )));
        };
        let thrown_object = match raised_error.thrown_object {
            Some(thrown_object) => thrown_object,
            None => self.create_error_object(
                &raised_error.thrown_error,
                raised_error
                    .builtin_trace_entry
                    .map(|trace_entry| *trace_entry),
                &top_frame,
                error_line,
            ),
        };
        if !can_catch {
            self.frame_items.push(top_frame);
            return Some(self.make_uncaught_stop(&thrown_object));
        }
        let instruction_index = top_frame.instruction_index;
        self.unwind_exception(top_frame, thrown_object, instruction_index)
    }
}

/// The table key a property slot uses; none when it is inaccessible.
fn get_slot_key(property_slot: &PropertySlot, property_name: &PhpString) -> Option<PhpString> {
    match property_slot {
        PropertySlot::Declared(runtime_property) => Some(runtime_property.table_key.clone()),
        PropertySlot::Dynamic | PropertySlot::StaticAsDynamic => Some(property_name.clone()),
        PropertySlot::Inaccessible(_) => None,
    }
}

/// Stores a property value, through the reference if the property is
/// bound to one. The old value is dropped after the table is released.
fn store_property_value(object_handle: &ObjectHandle, table_key: PhpString, new_value: PhpValue) {
    let old_value = object_handle.update_property_table(|property_table| {
        let property_key = ArrayKey::String(table_key);
        match property_table.get_value_mut(&property_key) {
            Some(PhpValue::Reference(php_reference)) => {
                php_reference.set_value(new_value);
                None
            }
            Some(stored_value) => Some(std::mem::replace(stored_value, new_value)),
            None => {
                property_table.set_value(property_key, new_value);
                None
            }
        }
    });
    drop(old_value);
}

/// "Cannot access private property A::$x".
fn make_inaccessible_error(
    visibility: MemberVisibility,
    object_class: &RuntimeClass,
    property_name: &PhpString,
) -> RaisedError {
    ThrownError::create_error(
        "Error",
        format!(
            "Cannot access {} property {}::${}",
            get_visibility_word(visibility),
            object_class.get_name_text(),
            property_name.convert_to_lossy_text()
        ),
    )
    .into()
}

/// "Call to undefined method A::f()", or "Call to private method A::f()
/// from global scope".
fn make_method_error(
    found_method: Option<&RuntimeMethod>,
    runtime_class: &RuntimeClass,
    method_name: &PhpString,
    scope_class: Option<&Rc<RuntimeClass>>,
) -> RaisedError {
    let error_message = match found_method {
        Some(runtime_method) => format!(
            "Call to {} method {}::{}() from {}",
            get_visibility_word(runtime_method.visibility),
            runtime_method.declaring_class_name.convert_to_lossy_text(),
            method_name.convert_to_lossy_text(),
            describe_scope(scope_class)
        ),
        None => format!(
            "Call to undefined method {}::{}()",
            runtime_class.get_name_text(),
            method_name.convert_to_lossy_text()
        ),
    };
    ThrownError::create_error("Error", error_message).into()
}

/// "global scope" or "scope A", for visibility errors.
fn describe_scope(scope_class: Option<&Rc<RuntimeClass>>) -> String {
    match scope_class {
        Some(scope_class) => format!("scope {}", scope_class.get_name_text()),
        None => "global scope".to_string(),
    }
}

/// A value's type as PHP names it in messages: `true` and `false` for
/// bools (php-src's `zend_zval_value_name`).
pub(super) fn describe_value_type(php_value: &PhpValue) -> String {
    match php_value.resolve_reference() {
        PhpValue::Bool(true) => "true".to_string(),
        PhpValue::Bool(false) => "false".to_string(),
        other_value => other_value.get_type_name(),
    }
}

/// "class", "interface", "trait" or "enum", for messages.
pub(super) fn get_flavor_word(class_flavor: ClassFlavor) -> &'static str {
    match class_flavor {
        ClassFlavor::Class => "class",
        ClassFlavor::Interface => "interface",
        ClassFlavor::Trait => "trait",
        ClassFlavor::Enum => "enum",
    }
}

/// Enum cases can't be changed: their `name` and `value` are readonly
/// and they can't get other properties.
fn check_enum_write(
    object_class: &RuntimeClass,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
    action_word: &str,
) -> Result<(), RaisedError> {
    // A closure, a `WeakReference` and a `WeakMap` can't get properties
    // either (php-src's `ZEND_ACC_NO_DYNAMIC_PROPERTIES`).
    let is_closed_class = match &object_class.lower_name[..] {
        b"closure" => true,
        // Unsetting a property they don't have does nothing.
        b"weakreference" | b"weakmap" => action_word != "unset",
        _ => false,
    };
    if is_closed_class {
        return Err(ThrownError::create_error(
            "Error",
            format!(
                "Cannot create dynamic property {}::${}",
                object_class.get_name_text(),
                property_name.convert_to_lossy_text()
            ),
        )
        .into());
    }
    if object_class.class_flavor != ClassFlavor::Enum {
        return Ok(());
    }
    let error_message = if object_handle.read_property(property_name).is_some() {
        format!(
            "Cannot {action_word} readonly property {}::${}",
            object_class.get_name_text(),
            property_name.convert_to_lossy_text()
        )
    } else {
        format!(
            "Cannot create dynamic property {}::${}",
            object_class.get_name_text(),
            property_name.convert_to_lossy_text()
        )
    };
    Err(ThrownError::create_error("Error", error_message).into())
}

/// Whether two backing values are the same (`===`).
fn is_same_backing_value(first_value: &PhpValue, second_value: &PhpValue) -> bool {
    match (first_value, second_value) {
        (PhpValue::Int(first_int), PhpValue::Int(second_int)) => first_int == second_int,
        (PhpValue::String(first_string), PhpValue::String(second_string)) => {
            first_string == second_string
        }
        _ => false,
    }
}

/// The hooked property an access goes through: a declared property with
/// hooks, unless the code running is one of its own hooks (where
/// `$this->name` is the stored value).
fn find_active_hook(
    property_slot: &PropertySlot,
    current_frame: &CallFrame,
    object_handle: &ObjectHandle,
) -> Option<Rc<RuntimeProperty>> {
    let PropertySlot::Declared(runtime_property) = property_slot else {
        return None;
    };
    let is_own_hook = current_frame.hook_property_name.as_ref()
        == Some(&runtime_property.property_name)
        && current_frame
            .this_object
            .as_ref()
            .is_some_and(|this_object| this_object.is_same_object(object_handle));
    if !runtime_property.has_hook() || is_own_hook {
        return None;
    }
    Some(runtime_property.clone())
}

/// "Property A::$v is read-only" (or write-only).
fn make_hook_error(
    object_class: &RuntimeClass,
    property_name: &PhpString,
    state_text: &str,
) -> RaisedError {
    ThrownError::create_error(
        "Error",
        format!(
            "Property {}::${} {state_text}",
            object_class.get_name_text(),
            property_name.convert_to_lossy_text()
        ),
    )
    .into()
}

/// The error of an internal class whose handlers keep some properties to
/// themselves (`DatePeriod`'s `start`, ...): writing or unsetting one
/// throws ([`ObjectPayload::describe_property_write_error`]).
fn check_payload_write(
    object_handle: &ObjectHandle,
    object_class: &RuntimeClass,
    property_name: &PhpString,
    is_unset: bool,
) -> Result<(), RaisedError> {
    let Some(native_payload) = object_handle.get_native_payload() else {
        return Ok(());
    };
    match native_payload.describe_property_write_error(
        property_name,
        is_unset,
        &object_class.get_name_text(),
    ) {
        Some(error_message) => Err(ThrownError::create_error(
            native_payload.get_write_error_class(),
            error_message,
        )
        .into()),
        None => Ok(()),
    }
}

/// True when the object's property accesses go to its elements
/// (`ArrayObject::ARRAY_AS_PROPS`).
fn has_element_properties(object_handle: &ObjectHandle) -> bool {
    object_handle
        .get_native_payload()
        .is_some_and(|native_payload| native_payload.has_element_properties())
}

/// The call that computes a constant expression of `scope_class` (an
/// initializer function).
fn make_initializer_call(
    initializer_handle: &FunctionHandle,
    scope_class: Rc<RuntimeClass>,
) -> PendingCall {
    PendingCall {
        call_target: CallTarget::User(initializer_handle.clone()),
        display_name: PhpString::default(),
        positional_items: Vec::new(),
        named_items: Vec::new(),
        method_context: Some(MethodContext {
            this_object: None,
            static_scope_id: scope_class.class_id,
            scope_class: scope_class.clone(),
            static_class: scope_class,
            hook_property_name: None,
        }),
        magic_name: None,
        captured_items: Vec::new(),
        function_label: None,
    }
}
