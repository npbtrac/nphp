//! Extensions: loading their stubs and running their Rust handlers.
//!
//! Each extension ([`ExtensionModule`]) declares its functions and classes
//! in a PHP stub. The stub is compiled like any PHP file, once per process;
//! then every function or method that has a Rust handler gets its body
//! replaced by a `CallNative` instruction (after the code that fills in
//! default values). A built-in function is then called exactly like a PHP
//! one: a frame, its arguments bound and type-checked, so named
//! arguments, defaults and by-reference parameters need nothing special.
//!
//! The functions are marked internal (`CompiledFunction::is_internal`):
//! their warnings and exceptions point at the line that called them, and
//! a call they make shows as `[internal function]` in stack traces, as
//! in PHP.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

use nphp_compiler::bytecode::{CompiledScript, Instruction};
use nphp_ext_api::{
    ArithmeticOperator, ArrayKey, ClassDescription, ClassRelation, ClosureDescription,
    ConstantDescription, DiagnosticLevel, EngineInspector, ExtensionDescription, ExtensionModule,
    ExtensionStateMap, FiberDescription, FileAccess, FunctionDescription, FunctionTarget,
    GeneratorDescription, GlobalConstantDescription, IniValueChecker, NativeContext, NativeError,
    NativeHandler, NativeResult, ObjectHandle, PayloadMaker, PhpArray, PhpString, PhpValue,
    PropertyDescription, RuntimeDiagnostic, RuntimeSetting,
};

use super::class_registry::RuntimeClass;
use super::{
    CallFrame, FunctionHandle, InstructionFlow, RaisedError, ScriptRunner, type_operation,
};
use crate::value_operation::ThrownError;

/// The path that messages show for a stub (never seen in practice: an
/// internal function's messages use its caller's file).
const STUB_UNIT_PATH: &str = "[internal]";

/// The extensions' data in one request.
#[derive(Default)]
pub(super) struct ExtensionRegistry {
    /// The extension that owns each loaded stub, by the stub's address.
    pub(super) stub_module_map: HashMap<usize, &'static ExtensionModule>,
    /// What makes the Rust data of a new object, by lowercase class name.
    pub(super) payload_maker_map: HashMap<Vec<u8>, PayloadMaker>,
    /// The checks of the settings that have one, by name.
    pub(super) ini_checker_map: HashMap<String, IniValueChecker>,
    /// The deprecations of the settings that have one, by name.
    pub(super) ini_deprecation_map: HashMap<String, nphp_ext_api::IniDeprecation>,
    pub(super) extension_state: ExtensionStateMap,
    /// The loaded extensions, in load order.
    pub(super) extension_name_items: Vec<&'static str>,
}

impl ScriptRunner<'_> {
    /// Loads every extension of the setting: its constants, INI settings,
    /// functions and classes.
    pub(super) fn load_extension_items(&mut self) {
        let saved_path = self.active_unit_path.clone();
        self.load_module_items();
        self.active_unit_path = saved_path;
    }

    fn load_module_items(&mut self) {
        self.load_extension_modules();
        // `disable_functions`: the named functions don't exist.
        if let Some(disabled_text) = self.read_startup_setting("disable_functions") {
            for function_name in disabled_text.split(',') {
                let lower_name = function_name.trim().to_ascii_lowercase();
                if !lower_name.is_empty() {
                    self.function_map.remove(lower_name.as_bytes());
                }
            }
        }
    }

    fn load_extension_modules(&mut self) {
        let module_items = self.vm_setting.extension_items.clone();
        for extension_module in module_items {
            let compiled_stub = compile_extension_stub(extension_module);
            let stub_path: Rc<str> = Rc::from(STUB_UNIT_PATH);
            self.extension_registry
                .stub_module_map
                .insert(Arc::as_ptr(&compiled_stub) as usize, extension_module);
            self.extension_registry
                .extension_name_items
                .push(extension_module.extension_name);
            nphp_ext_api::php_stream::register_extension_streams(
                &mut self.extension_registry.extension_state,
                extension_module.stream_wrapper_items,
                extension_module.stream_filter_items,
            );
            for ini_entry in extension_module.ini_items {
                // The last `-d` for the setting wins over its default,
                // unless the setting's check rejects it.
                let default_value = PhpString::from(ini_entry.default_value);
                let given_value = self
                    .vm_setting
                    .extension_ini_items
                    .iter()
                    .rev()
                    .find(|(setting_name, _)| setting_name == ini_entry.setting_name)
                    .map(|(_, setting_value)| PhpString::from(setting_value.as_str()));
                if given_value.is_some()
                    && let Some(setting_deprecation) = ini_entry.setting_deprecation
                    && setting_deprecation.deprecation_timing
                        == nphp_ext_api::DeprecationTiming::BeforeCheck
                {
                    self.report_startup_deprecation(setting_deprecation.deprecation_text);
                }
                let is_configured = given_value.is_some();
                let setting_value = match (given_value, ini_entry.check_value) {
                    (Some(given_value), Some(check_value)) => {
                        match check_value(&given_value, &default_value) {
                            Ok(()) => given_value,
                            Err(warning_text) => {
                                if !warning_text.is_empty() {
                                    self.report_startup_warning(&warning_text);
                                }
                                default_value
                            }
                        }
                    }
                    (Some(given_value), None) => given_value,
                    (None, _) => default_value,
                };
                self.ini_store.insert_extension_directive(
                    extension_module.extension_name,
                    ini_entry.setting_name,
                    setting_value,
                    is_configured,
                );
                if let Some(check_value) = ini_entry.check_value {
                    self.extension_registry
                        .ini_checker_map
                        .insert(ini_entry.setting_name.to_string(), check_value);
                }
                if let Some(setting_deprecation) = ini_entry.setting_deprecation {
                    self.extension_registry
                        .ini_deprecation_map
                        .insert(ini_entry.setting_name.to_string(), setting_deprecation);
                }
            }
            if let Some(add_constants) = extension_module.constant_items {
                let mut constant_items = Vec::new();
                add_constants(&mut constant_items);
                for (constant_name, constant_value) in constant_items {
                    let normalized_name = super::normalize_constant_name(constant_name.as_bytes());
                    self.constant_origin_map.insert(
                        normalized_name.clone(),
                        super::ConstantOrigin {
                            declared_name: PhpString::from(constant_name.as_str()),
                            declaration_index: self.constant_origin_map.len(),
                            file_path: None,
                            extension_name: Some(extension_module.extension_name),
                            attribute_source: None,
                        },
                    );
                    self.constant_map.insert(normalized_name, constant_value);
                }
            }
            for native_class in extension_module.class_items {
                if let Some(create_payload) = native_class.create_payload {
                    self.extension_registry.payload_maker_map.insert(
                        native_class.class_name.to_ascii_lowercase().into_bytes(),
                        create_payload,
                    );
                }
            }
            // Only the functions with a handler exist: the others aren't
            // written yet, and `function_exists()` must say so.
            for function_index in &compiled_stub.early_function_items {
                let function_handle = FunctionHandle {
                    compiled_script: compiled_stub.clone(),
                    function_index: Some(*function_index),
                    unit_path: stub_path.clone(),
                };
                if !matches!(
                    function_handle.get_function().instruction_items.last(),
                    Some(Instruction::CallNative { native_index }) if *native_index != UNSUPPORTED_NATIVE_INDEX
                ) {
                    continue;
                }
                let lower_name = function_handle
                    .get_function()
                    .function_name
                    .to_ascii_lowercase();
                self.function_map.insert(lower_name, function_handle);
            }
            self.loaded_unit_items.push(compiled_stub.clone());
            // The classes, then the top level: its `const` statements.
            let _ = self.declare_early_class_items(&compiled_stub, &stub_path);
            let mut stub_frame = self.create_frame(
                FunctionHandle {
                    compiled_script: compiled_stub,
                    function_index: None,
                    unit_path: stub_path.clone(),
                },
                None,
                stub_path,
                0,
                Vec::new(),
            );
            stub_frame.is_call_boundary = true;
            stub_frame.is_global_scope = true;
            self.frame_items.push(stub_frame);
            let run_stop = self.run_frame_stack();
            if !matches!(run_stop, super::RunStop::BoundaryReturned(_)) {
                let stop_text = match &run_stop {
                    super::RunStop::BoundaryThrown(thrown_object) => {
                        self.format_exception_text(thrown_object)
                    }
                    super::RunStop::Fatal(error_message, line_number, ..) => {
                        format!("{error_message} on line {line_number}")
                    }
                    _ => "it stopped early".to_string(),
                };
                panic!(
                    "the stub of extension {} doesn't run: {stop_text}",
                    extension_module.extension_name
                );
            }
        }
    }

    /// `STDIN`, `STDOUT` and `STDERR`: the command line opens them after
    /// the extensions start, replacing the stub's placeholders.
    pub(super) fn define_standard_streams(&mut self) {
        if !self.constant_map.contains_key(b"STDIN".as_slice()) {
            return;
        }
        for (constant_name, resource_handle) in
            nphp_ext_api::php_stream::create_standard_stream_items()
        {
            self.constant_map.insert(
                constant_name.as_bytes().to_vec(),
                PhpValue::Resource(resource_handle),
            );
        }
    }

    /// An `include` of a path a stream serves: a user stream wrapper's
    /// (its own protocol, or `file` taken over), or `php://filter`.
    /// `Ok(None)` when it isn't such a path; else whether it opened, and
    /// then the path it is known by and its source, which `is_included`
    /// (the path seen before, for `include_once`) leaves unread.
    #[allow(clippy::type_complexity)]
    pub(super) fn read_wrapper_include(
        &mut self,
        current_frame: &mut CallFrame,
        include_keyword: &'static str,
        path_bytes: &[u8],
        is_included: &dyn Fn(&ScriptRunner, &[u8]) -> bool,
    ) -> Result<Option<Option<(Vec<u8>, Option<Vec<u8>>)>>, RaisedError> {
        let mut native_context = FrameNativeContext {
            script_runner: self,
            current_frame,
            pending_error: None,
            function_label: Some(include_keyword),
        };
        if !nphp_ext_api::php_stream::needs_include_stream(&mut native_context, path_bytes) {
            return Ok(None);
        }
        let open_result =
            nphp_ext_api::php_stream::open_include_stream(&mut native_context, path_bytes);
        let include_result = match open_result {
            Ok(Some((resource_handle, known_path))) => {
                if is_included(native_context.script_runner, &known_path) {
                    nphp_ext_api::php_stream::close_stream_resource(
                        &mut native_context,
                        &resource_handle,
                    );
                    Ok(Some(Some((known_path, None))))
                } else {
                    let source_bytes = nphp_ext_api::php_stream::read_include_source(
                        &mut native_context,
                        &resource_handle,
                    );
                    Ok(Some(Some((known_path, Some(source_bytes)))))
                }
            }
            Ok(None) => Ok(Some(None)),
            Err(native_error) => Err(convert_native_error(native_error)),
        };
        if let Some(pending_error) = native_context.pending_error.take() {
            return Err(pending_error);
        }
        include_result
    }

    /// Runs stream code the engine starts itself (a freed stream's filters
    /// flushing) on the running frame; the exception it left, if any.
    pub(super) fn run_stream_cleanup(
        &mut self,
        stream_operation: impl FnOnce(&mut dyn NativeContext),
    ) -> Result<(), RaisedError> {
        // The calls and warnings are at the line running now (the
        // `unset()` that freed the stream), as the frame's call line for
        // the time being.
        let running_line = self.find_current_line();
        let Some(mut current_frame) = self.frame_items.pop() else {
            return Ok(());
        };
        let frame_call_line = std::mem::replace(&mut current_frame.call_line, running_line);
        let mut native_context = FrameNativeContext {
            script_runner: self,
            current_frame: &mut current_frame,
            pending_error: None,
            function_label: None,
        };
        stream_operation(&mut native_context);
        let pending_error = native_context.pending_error.take();
        current_frame.call_line = frame_call_line;
        self.frame_items.push(current_frame);
        match pending_error {
            Some(pending_error) => Err(pending_error),
            None => Ok(()),
        }
    }

    /// Runs one of an object's property handlers
    /// (`nphp_ext_api::NativePropertyHandler`) on `current_frame`, or on
    /// the running frame when there is none; `None` when the handler
    /// leaves the property alone.
    pub(super) fn run_property_hook<ResultType>(
        &mut self,
        current_frame: Option<&mut CallFrame>,
        property_hook: impl FnOnce(&mut dyn NativeContext) -> Option<Result<ResultType, NativeError>>,
    ) -> Option<Result<ResultType, RaisedError>> {
        let mut popped_frame = None;
        let hook_frame = match current_frame {
            Some(current_frame) => current_frame,
            None => popped_frame.insert(self.frame_items.pop()?),
        };
        let mut native_context = FrameNativeContext {
            script_runner: self,
            current_frame: hook_frame,
            pending_error: None,
            function_label: None,
        };
        let hook_result = property_hook(&mut native_context);
        let pending_error = native_context.pending_error.take();
        if let Some(popped_frame) = popped_frame {
            self.frame_items.push(popped_frame);
        }
        match (hook_result, pending_error) {
            (_, Some(pending_error)) => Some(Err(pending_error)),
            (None, None) => None,
            (Some(Ok(hook_value)), None) => Some(Ok(hook_value)),
            (Some(Err(native_error)), None) => Some(Err(convert_native_error(native_error))),
        }
    }

    /// A warning while the extensions start ("PHP Startup: ..."), which
    /// PHP reports in no file.
    fn report_startup_deprecation(&mut self, deprecation_text: &str) {
        if self
            .vm_setting
            .is_level_reported(DiagnosticLevel::Deprecated)
        {
            self.write_error_text(&format!(
                "\nDeprecated: PHP Startup: {deprecation_text} in Unknown on line 0\n"
            ));
        }
    }

    fn report_startup_warning(&mut self, warning_text: &str) {
        if self.vm_setting.is_level_reported(DiagnosticLevel::Warning) {
            self.write_error_text(&format!(
                "\nWarning: PHP Startup: {warning_text} in Unknown on line 0\n"
            ));
        }
    }

    /// Runs a `CallNative` instruction: the handler, on this frame.
    pub(super) fn run_native_call(
        &mut self,
        current_frame: &mut CallFrame,
        native_index: u32,
    ) -> Result<InstructionFlow, RaisedError> {
        let stub_key = Arc::as_ptr(&current_frame.function_handle.compiled_script) as usize;
        let extension_module = self.extension_registry.stub_module_map[&stub_key];
        let Some(native_handler) = find_native_handler(extension_module, native_index as usize)
        else {
            return Err(RaisedError::from_stop(super::RunStop::Unsupported(
                format!(
                    "nphp: not supported yet: {}() in {} on line {}",
                    type_operation::get_frame_label(current_frame),
                    current_frame.call_path,
                    current_frame.call_line
                ),
            )));
        };
        let mut native_context = FrameNativeContext {
            script_runner: self,
            current_frame,
            pending_error: None,
            function_label: None,
        };
        let native_result = native_handler(&mut native_context);
        if let Some(pending_error) = native_context.pending_error.take() {
            return Err(pending_error);
        }
        match native_result {
            Ok(return_value) => Ok(InstructionFlow::Return(return_value)),
            Err(native_error) => Err(convert_native_error(native_error)),
        }
    }

    /// Gives a new object of `runtime_class` the Rust data of its nearest
    /// built-in ancestor that has some.
    pub(super) fn attach_native_payload(
        &self,
        runtime_class: &RuntimeClass,
        object_handle: &ObjectHandle,
    ) {
        if self.extension_registry.payload_maker_map.is_empty() {
            return;
        }
        let mut class_cursor = Some(runtime_class);
        while let Some(current_class) = class_cursor {
            if let Some(create_payload) = self
                .extension_registry
                .payload_maker_map
                .get(&current_class.lower_name)
            {
                object_handle.set_native_payload(create_payload());
                return;
            }
            class_cursor = current_class.parent_class.as_deref();
        }
    }
}

/// The `CallNative` index of a method that has no handler yet.
const UNSUPPORTED_NATIVE_INDEX: u32 = u32::MAX;

/// The handler at `native_index`: the function handlers first, then the
/// method handlers.
fn find_native_handler(
    extension_module: &ExtensionModule,
    native_index: usize,
) -> Option<NativeHandler> {
    let function_count = extension_module.function_items.len();
    if native_index < function_count {
        return Some(extension_module.function_items[native_index].1);
    }
    extension_module
        .method_items
        .get(native_index - function_count)
        .map(|(_, _, native_handler)| *native_handler)
}

/// An extension's error, as the engine raises it.
pub(super) fn convert_native_error(native_error: NativeError) -> RaisedError {
    match native_error {
        NativeError::Throw {
            class_name,
            error_message,
        } => ThrownError::create_error(intern_class_name(&class_name), error_message).into(),
        NativeError::ThrowObject(thrown_object) => RaisedError {
            thrown_error: ThrownError::create_error("Error", String::new()),
            is_fatal_error: false,
            builtin_trace_entry: None,
            stop_reason: None,
            thrown_object: Some(thrown_object),
        },
        NativeError::Pending(pending_box) => match pending_box.downcast::<RaisedError>() {
            Ok(raised_error) => *raised_error,
            Err(_) => {
                ThrownError::create_error("Error", "An extension raised an unknown error").into()
            }
        },
    }
}

/// A class name that lives as long as the process: the engine's errors
/// name their class with a `&'static str`.
fn intern_class_name(class_name: &str) -> &'static str {
    static INTERNED_NAME_SET: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let mut name_map = INTERNED_NAME_SET
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
    if let Some(interned_name) = name_map.get(class_name) {
        return interned_name;
    }
    let interned_name: &'static str = Box::leak(class_name.to_string().into_boxed_str());
    name_map.insert(class_name.to_string(), interned_name);
    interned_name
}

/// An extension's stub, compiled and patched once per process.
fn compile_extension_stub(extension_module: &'static ExtensionModule) -> Arc<CompiledScript> {
    static STUB_CACHE_MAP: OnceLock<Mutex<HashMap<usize, Arc<CompiledScript>>>> = OnceLock::new();
    let module_key = extension_module as *const ExtensionModule as usize;
    let mut stub_map = STUB_CACHE_MAP
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
    if let Some(compiled_stub) = stub_map.get(&module_key) {
        return compiled_stub.clone();
    }
    let compiled_stub = Arc::new(build_extension_stub(extension_module));
    stub_map.insert(module_key, compiled_stub.clone());
    compiled_stub
}

fn build_extension_stub(extension_module: &ExtensionModule) -> CompiledScript {
    let stub_source = extension_module.stub_source.as_bytes();
    let parse_result = nphp_syntax::parse_source(stub_source);
    if let Some(first_error) = parse_result.error_items.first() {
        panic!(
            "the stub of extension {} doesn't parse: {}",
            extension_module.extension_name, first_error.error_message
        );
    }
    let mut compiled_stub = match nphp_compiler::compile_extension_stub(
        &parse_result.source_file,
        stub_source,
        STUB_UNIT_PATH,
    ) {
        Ok(compiled_stub) => compiled_stub,
        Err(compile_error) => panic!(
            "the stub of extension {} doesn't compile: {compile_error:?}",
            extension_module.extension_name
        ),
    };
    // Which function each method is.
    let mut method_owner_map: HashMap<u32, (Vec<u8>, Vec<u8>)> = HashMap::new();
    for compiled_class in &compiled_stub.class_items {
        for method_info in &compiled_class.method_items {
            method_owner_map.insert(
                method_info.function_index,
                (
                    compiled_class.class_name.to_ascii_lowercase(),
                    method_info.method_name.to_ascii_lowercase(),
                ),
            );
        }
    }
    compiled_stub.main_function.is_internal = true;
    let function_count = extension_module.function_items.len();
    for (function_index, compiled_function) in compiled_stub.function_items.iter_mut().enumerate() {
        compiled_function.is_internal = true;
        let native_index = match method_owner_map.get(&(function_index as u32)) {
            Some((class_name, method_name)) => extension_module
                .method_items
                .iter()
                .position(|(handler_class, handler_method, _)| {
                    handler_class.as_bytes().eq_ignore_ascii_case(class_name)
                        && handler_method.as_bytes().eq_ignore_ascii_case(method_name)
                })
                .map(|method_position| function_count + method_position),
            None => extension_module
                .function_items
                .iter()
                .position(|(handler_name, _)| {
                    handler_name
                        .as_bytes()
                        .eq_ignore_ascii_case(&compiled_function.function_name)
                }),
        };
        // A method without a handler stops with "not supported yet"; a
        // function without one isn't declared.
        let native_index = match native_index {
            Some(native_index) => native_index as u32,
            None if method_owner_map.contains_key(&(function_index as u32)) => {
                UNSUPPORTED_NATIVE_INDEX
            }
            None => continue,
        };
        // The body is `{}`: its last instruction is the implicit
        // `return`, which the handler takes the place of.
        if let Some(Instruction::Return { .. }) = compiled_function.instruction_items.last() {
            let last_index = compiled_function.instruction_items.len() - 1;
            compiled_function.instruction_items[last_index] =
                Instruction::CallNative { native_index };
        }
    }
    compiled_stub
}

/// The engine as a running handler sees it.
struct FrameNativeContext<'context, 'run> {
    script_runner: &'context mut ScriptRunner<'run>,
    current_frame: &'context mut CallFrame,
    /// An exception an error handler threw while the function ran; it
    /// replaces the function's result.
    pending_error: Option<RaisedError>,
    /// The name messages give the function, when it isn't the frame's
    /// (`include` reading through a stream wrapper).
    function_label: Option<&'static str>,
}

impl FrameNativeContext<'_, '_> {
    fn find_parameter_slot(&self, parameter_index: usize) -> Option<usize> {
        self.current_frame
            .function_handle
            .get_function()
            .parameter_items
            .get(parameter_index)
            .map(|parameter_info| parameter_info.variable_slot as usize)
    }

    /// A pending error stops further calls into PHP code.
    fn make_pending_marker() -> NativeError {
        NativeError::Pending(Box::new(()))
    }

    fn take_call_result(&mut self, call_result: Result<PhpValue, RaisedError>) -> NativeResult {
        call_result.map_err(|raised_error| NativeError::Pending(Box::new(raised_error)))
    }
}

impl NativeContext for FrameNativeContext<'_, '_> {
    fn get_argument_count(&self) -> usize {
        let compiled_function = self.current_frame.function_handle.get_function();
        let mut argument_count = 0;
        for (parameter_index, parameter_info) in
            compiled_function.parameter_items.iter().enumerate()
        {
            if !self.current_frame.passed_parameter_items[parameter_index] {
                continue;
            }
            if parameter_info.is_variadic {
                if let Some(PhpValue::Array(variadic_array)) =
                    &self.current_frame.variable_slot_items[parameter_info.variable_slot as usize]
                {
                    argument_count = parameter_index + variadic_array.get_length();
                }
            } else {
                argument_count = parameter_index + 1;
            }
        }
        argument_count
    }

    fn read_argument(&self, parameter_index: usize) -> PhpValue {
        self.find_parameter_slot(parameter_index)
            .and_then(|slot_index| self.current_frame.variable_slot_items[slot_index].as_ref())
            .map(PhpValue::resolve_reference)
            .unwrap_or_default()
    }

    fn is_argument_passed(&self, parameter_index: usize) -> bool {
        self.current_frame
            .passed_parameter_items
            .get(parameter_index)
            .copied()
            .unwrap_or(false)
    }

    fn write_reference_argument(&mut self, parameter_index: usize, new_value: PhpValue) {
        let Some(slot_index) = self.find_parameter_slot(parameter_index) else {
            return;
        };
        match &self.current_frame.variable_slot_items[slot_index] {
            Some(PhpValue::Reference(php_reference)) => php_reference.set_value(new_value),
            _ => self.current_frame.variable_slot_items[slot_index] = Some(new_value),
        }
    }

    fn read_reference_argument(
        &self,
        parameter_index: usize,
    ) -> Option<nphp_ext_api::PhpReference> {
        let slot_index = self.find_parameter_slot(parameter_index)?;
        match &self.current_frame.variable_slot_items[slot_index] {
            Some(PhpValue::Reference(php_reference)) => Some(php_reference.clone()),
            _ => None,
        }
    }

    fn update_reference_argument(
        &mut self,
        parameter_index: usize,
        update_value: &mut dyn FnMut(&mut PhpValue),
    ) {
        let Some(slot_index) = self.find_parameter_slot(parameter_index) else {
            return;
        };
        match &mut self.current_frame.variable_slot_items[slot_index] {
            Some(PhpValue::Reference(php_reference)) => {
                php_reference.update_value(|slot_value| update_value(slot_value))
            }
            Some(slot_value) => update_value(slot_value),
            None => {}
        }
    }

    fn convert_to_array_key(&mut self, key_value: &PhpValue) -> Result<ArrayKey, NativeError> {
        let mut diagnostic_items = Vec::new();
        let key_result = crate::element_access::convert_to_array_key(
            &key_value.resolve_reference(),
            "array",
            &mut diagnostic_items,
        );
        for runtime_diagnostic in diagnostic_items {
            self.report_diagnostic(
                runtime_diagnostic.diagnostic_level,
                runtime_diagnostic.diagnostic_message,
            );
        }
        key_result.map_err(|thrown_error| {
            NativeError::create_throw(thrown_error.class_name, thrown_error.error_message)
        })
    }

    fn get_this_object(&self) -> Option<ObjectHandle> {
        self.current_frame.this_object.clone()
    }

    fn get_called_class_name(&self) -> Option<PhpString> {
        self.current_frame
            .static_class
            .as_ref()
            .map(|static_class| static_class.class_name.clone())
    }

    fn get_function_name(&self) -> String {
        match self.function_label {
            Some(function_label) => function_label.to_string(),
            None => type_operation::get_frame_label(self.current_frame),
        }
    }

    fn is_caller_strict(&self) -> bool {
        self.script_runner
            .frame_items
            .last()
            .is_some_and(|caller_frame| caller_frame.function_handle.get_function().is_strict)
    }

    fn get_runtime_setting(&self) -> RuntimeSetting {
        self.script_runner.vm_setting.runtime_setting
    }

    fn write_output(&mut self, output_bytes: &[u8]) -> bool {
        self.script_runner.write_output_bytes(output_bytes)
    }

    fn keep_pending_error(&mut self, native_error: NativeError) {
        if self.pending_error.is_none() {
            self.pending_error = Some(convert_native_error(native_error));
        }
    }

    fn write_standard_output(&mut self, output_bytes: &[u8]) -> bool {
        self.script_runner
            .standard_output
            .write_all(output_bytes)
            .is_ok()
    }

    fn write_standard_error(&mut self, error_bytes: &[u8]) -> bool {
        use std::io::Write as _;
        let _ = self.script_runner.standard_output.flush();
        std::io::stderr().write_all(error_bytes).is_ok()
    }

    fn flush_standard_output(&mut self) {
        let _ = self.script_runner.standard_output.flush();
    }

    fn find_output_start(&self) -> Option<(String, u32)> {
        self.script_runner
            .engine_state
            .output_start
            .as_ref()
            .map(|(output_path, output_line)| (output_path.to_string(), *output_line))
    }

    fn report_diagnostic(&mut self, diagnostic_level: DiagnosticLevel, diagnostic_message: String) {
        self.script_runner.diagnostic_items.push(RuntimeDiagnostic {
            diagnostic_level,
            diagnostic_message,
        });
        let call_line = self.current_frame.call_line;
        // A call the function made may have left another file active.
        self.script_runner.active_unit_path = self.current_frame.call_path.clone();
        if let Err(raised_error) = self
            .script_runner
            .flush_diagnostic_items(call_line, Some(self.current_frame))
            && self.pending_error.is_none()
        {
            self.pending_error = Some(raised_error);
        }
    }

    fn run_released_destructors(&mut self) -> Result<(), NativeError> {
        if !nphp_runtime::php_object::has_pending_destructor_items() {
            return Ok(());
        }
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let release_result = self
            .script_runner
            .run_parked_destructors(self.current_frame);
        self.take_call_result(release_result.map(|()| PhpValue::Null))?;
        Ok(())
    }

    fn call_value(
        &mut self,
        callable_value: &PhpValue,
        argument_items: Vec<PhpValue>,
    ) -> NativeResult {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let call_line = self.current_frame.call_line;
        // Warnings about the call itself are the caller's.
        self.script_runner.active_unit_path = self.current_frame.call_path.clone();
        let call_result = self.script_runner.call_callable_value(
            Some(self.current_frame),
            callable_value,
            argument_items,
            call_line,
        );
        self.take_call_result(call_result)
    }

    fn call_method(
        &mut self,
        object_handle: &ObjectHandle,
        method_name: &str,
        argument_items: Vec<PhpValue>,
    ) -> NativeResult {
        // A declared method is called directly, whatever its visibility,
        // as php-src's `zend_call_method()` does (`SplHeap` calls a
        // protected `compare()`); anything else goes through `__call`.
        let object_class = self.script_runner.get_object_class(object_handle);
        let Some(runtime_method) = object_class
            .method_map
            .get(method_name.to_ascii_lowercase().as_bytes())
            .cloned()
        else {
            let mut callable_array = nphp_ext_api::PhpArray::create_empty();
            let _ = callable_array.push_value(PhpValue::Object(object_handle.clone()));
            let _ = callable_array.push_value(PhpValue::from(method_name));
            return self.call_value(&PhpValue::Array(callable_array), argument_items);
        };
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let call_line = self.current_frame.call_line;
        self.script_runner.active_unit_path = self.current_frame.call_path.clone();
        let pending_call = self.script_runner.make_method_call(
            &runtime_method,
            (!runtime_method.is_static).then(|| object_handle.clone()),
            object_class,
            argument_items,
        );
        let call_result =
            self.script_runner
                .run_nested_call(Some(self.current_frame), pending_call, call_line);
        self.take_call_result(call_result)
    }

    fn apply_arithmetic(
        &mut self,
        arithmetic_operator: ArithmeticOperator,
        left_value: &PhpValue,
        right_value: &PhpValue,
    ) -> NativeResult {
        use nphp_compiler::bytecode::BinaryOperator;
        let binary_operator = match arithmetic_operator {
            ArithmeticOperator::Add => BinaryOperator::Add,
            ArithmeticOperator::Subtract => BinaryOperator::Subtract,
            ArithmeticOperator::Multiply => BinaryOperator::Multiply,
            ArithmeticOperator::Divide => BinaryOperator::Divide,
            ArithmeticOperator::Modulo => BinaryOperator::Modulo,
            ArithmeticOperator::Power => BinaryOperator::Power,
        };
        let mut diagnostic_items = Vec::new();
        let operation_result = crate::value_operation::compute_binary_operation(
            binary_operator,
            &left_value.resolve_reference(),
            &right_value.resolve_reference(),
            &self.script_runner.vm_setting.runtime_setting,
            &mut diagnostic_items,
        );
        for runtime_diagnostic in diagnostic_items {
            self.report_diagnostic(
                runtime_diagnostic.diagnostic_level,
                runtime_diagnostic.diagnostic_message,
            );
        }
        operation_result.map_err(|thrown_error| {
            NativeError::create_throw(thrown_error.class_name, thrown_error.error_message)
        })
    }

    fn check_callable(&mut self, callable_value: &PhpValue) -> bool {
        self.script_runner.check_callable_value(callable_value)
    }

    fn convert_to_string(&mut self, php_value: &PhpValue) -> Result<PhpString, NativeError> {
        let resolved_value = php_value.resolve_reference();
        if let PhpValue::Object(object_handle) = &resolved_value {
            if self.pending_error.is_some() {
                return Err(Self::make_pending_marker());
            }
            return match self
                .script_runner
                .convert_object_to_string(Some(self.current_frame), object_handle)
            {
                Ok(Some(string_value)) => Ok(string_value),
                Ok(None) => Err(NativeError::create_throw(
                    "Error",
                    format!(
                        "Object of class {} could not be converted to string",
                        object_handle.get_display_class_name()
                    ),
                )),
                Err(raised_error) => Err(NativeError::Pending(Box::new(raised_error))),
            };
        }
        let mut diagnostic_items = Vec::new();
        let string_value = crate::value_operation::convert_operand_to_string(
            &resolved_value,
            &self.script_runner.vm_setting.runtime_setting,
            &mut diagnostic_items,
        )
        .unwrap_or_default();
        for runtime_diagnostic in diagnostic_items {
            self.report_diagnostic(
                runtime_diagnostic.diagnostic_level,
                runtime_diagnostic.diagnostic_message,
            );
        }
        Ok(string_value)
    }

    fn create_object(
        &mut self,
        class_name: &str,
        argument_items: Vec<PhpValue>,
    ) -> Result<ObjectHandle, NativeError> {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let call_line = self.current_frame.call_line;
        let runtime_class = match self
            .script_runner
            .find_or_autoload_class(Some(self.current_frame), class_name.as_bytes())
        {
            Ok(Some(runtime_class)) => runtime_class,
            Ok(None) => {
                return Err(NativeError::create_throw(
                    "Error",
                    format!("Class \"{class_name}\" not found"),
                ));
            }
            Err(raised_error) => return Err(NativeError::Pending(Box::new(raised_error))),
        };
        let object_handle = self
            .script_runner
            .instantiate_class(self.current_frame, &runtime_class, call_line)
            .map_err(|raised_error| NativeError::Pending(Box::new(raised_error)))?;
        if let Some(constructor_method) = runtime_class.magic_method_set.constructor_method.clone()
        {
            let pending_call = self.script_runner.make_method_call(
                &constructor_method,
                Some(object_handle.clone()),
                runtime_class,
                argument_items,
            );
            let call_result = self.script_runner.run_nested_call(
                Some(self.current_frame),
                pending_call,
                call_line,
            );
            if call_result.is_err() {
                object_handle.mark_destructed();
            }
            self.take_call_result(call_result)?;
        }
        Ok(object_handle)
    }

    fn load_object_properties(
        &mut self,
        object_handle: &ObjectHandle,
        member_array: &nphp_ext_api::PhpArray,
    ) -> Result<(), NativeError> {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let object_class = self.script_runner.get_object_class(object_handle);
        for (member_key, member_value) in member_array.iterate_entry_items() {
            let member_value = member_value.resolve_reference();
            let (table_key, property_name) = match &member_key {
                ArrayKey::String(key_text) => {
                    // A mangled key (`\0Class\0name`) names `name`.
                    let key_bytes = key_text.get_byte_slice();
                    let name_bytes = match key_bytes.strip_prefix(b"\0") {
                        Some(mangled_rest) => mangled_rest
                            .iter()
                            .position(|key_byte| *key_byte == 0)
                            .map_or(mangled_rest, |split_index| &mangled_rest[split_index + 1..]),
                        None => key_bytes,
                    };
                    (key_text.clone(), PhpString::from(name_bytes))
                }
                ArrayKey::Int(int_key) => {
                    let key_text = PhpString::from(int_key.to_string().as_str());
                    (key_text.clone(), key_text)
                }
            };
            if let ArrayKey::String(_) = member_key
                && let Some(runtime_property) = object_class
                    .property_map
                    .get(property_name.get_byte_slice())
            {
                let property_key = ArrayKey::String(runtime_property.table_key.clone());
                object_handle.update_property_table(|property_table| {
                    property_table.set_value(property_key, member_value);
                });
                continue;
            }
            if let Err(raised_error) = self
                .script_runner
                .report_dynamic_property(&object_class, &property_name)
            {
                return Err(NativeError::Pending(Box::new(raised_error)));
            }
            let call_line = self.current_frame.call_line;
            self.script_runner.active_unit_path = self.current_frame.call_path.clone();
            if let Err(raised_error) = self
                .script_runner
                .flush_diagnostic_items(call_line, Some(self.current_frame))
            {
                return Err(NativeError::Pending(Box::new(raised_error)));
            }
            object_handle.update_property_table(|property_table| {
                property_table.set_value(ArrayKey::String(table_key), member_value);
            });
        }
        Ok(())
    }

    fn create_bare_object(&mut self, class_name: &str) -> Result<ObjectHandle, NativeError> {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let call_line = self.current_frame.call_line;
        let runtime_class = match self
            .script_runner
            .find_or_autoload_class(Some(self.current_frame), class_name.as_bytes())
        {
            Ok(Some(runtime_class)) => runtime_class,
            Ok(None) => {
                return Err(NativeError::create_throw(
                    "Error",
                    format!("Class \"{class_name}\" not found"),
                ));
            }
            Err(raised_error) => return Err(NativeError::Pending(Box::new(raised_error))),
        };
        self.script_runner
            .instantiate_class(self.current_frame, &runtime_class, call_line)
            .map_err(|raised_error| NativeError::Pending(Box::new(raised_error)))
    }

    fn has_method(&mut self, object_handle: &ObjectHandle, method_name: &str) -> bool {
        self.script_runner
            .get_object_class(object_handle)
            .method_map
            .contains_key(method_name.to_ascii_lowercase().as_bytes())
    }

    fn read_class_constant(&mut self, class_name: &str, constant_name: &str) -> NativeResult {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let runtime_class = match self
            .script_runner
            .find_or_autoload_class(Some(self.current_frame), class_name.as_bytes())
        {
            Ok(Some(runtime_class)) => runtime_class,
            Ok(None) => {
                return Err(NativeError::create_throw(
                    "Error",
                    format!("Class \"{class_name}\" not found"),
                ));
            }
            Err(raised_error) => return Err(NativeError::Pending(Box::new(raised_error))),
        };
        let call_line = self.current_frame.call_line;
        let reference_text = format!("{class_name}::{constant_name}");
        self.script_runner
            .read_class_constant(
                self.current_frame,
                &runtime_class,
                constant_name.as_bytes(),
                &reference_text,
                call_line,
            )
            .map_err(|raised_error| NativeError::Pending(Box::new(raised_error)))
    }

    fn read_debug_properties(
        &mut self,
        object_handle: &ObjectHandle,
    ) -> Result<nphp_ext_api::PhpArray, NativeError> {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let call_line = self.current_frame.call_line;
        match self.script_runner.describe_dumped_object(
            object_handle,
            Some(self.current_frame),
            call_line,
        ) {
            Ok(Some(described_array)) => Ok(described_array),
            Ok(None) => {
                let mut property_table = object_handle.get_shown_property_table();
                let uninitialized_key_items: Vec<_> = property_table
                    .iterate_entry_items()
                    .filter(|(_, property_value)| matches!(property_value, PhpValue::Uninitialized))
                    .map(|(property_key, _)| property_key)
                    .collect();
                for property_key in uninitialized_key_items {
                    property_table.remove_value(&property_key);
                }
                Ok(property_table)
            }
            Err(raised_error) => Err(NativeError::Pending(Box::new(raised_error))),
        }
    }

    fn is_enum_class(&mut self, class_name: &str) -> bool {
        self.script_runner
            .find_class(class_name.as_bytes())
            .is_some_and(|runtime_class| {
                runtime_class.class_flavor == nphp_compiler::bytecode::ClassFlavor::Enum
            })
    }

    fn is_internal_method(&mut self, object_handle: &ObjectHandle, method_name: &str) -> bool {
        self.script_runner
            .get_object_class(object_handle)
            .method_map
            .get(method_name.to_ascii_lowercase().as_bytes())
            .is_some_and(|runtime_method| runtime_method.is_internal_method())
    }

    fn replace_error_handling(&mut self, exception_class: Option<&str>) -> Option<String> {
        let old_class = std::mem::replace(
            &mut self.script_runner.engine_state.error_exception_class,
            exception_class.map(intern_class_name),
        );
        old_class.map(str::to_string)
    }

    fn is_catchable_error(&self, native_error: &NativeError) -> bool {
        match native_error {
            NativeError::Throw { .. } | NativeError::ThrowObject(_) => true,
            NativeError::Pending(pending_box) => pending_box
                .downcast_ref::<RaisedError>()
                .is_some_and(|raised_error| {
                    raised_error.stop_reason.is_none() && !raised_error.is_fatal_error
                }),
        }
    }

    fn resolve_iterator(
        &mut self,
        object_handle: &ObjectHandle,
    ) -> Result<ObjectHandle, NativeError> {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let call_line = self.current_frame.call_line;
        self.script_runner
            .resolve_iterator_object(Some(self.current_frame), object_handle.clone(), call_line)
            .and_then(|iterator_object| {
                ScriptRunner::check_generator_open(&iterator_object)?;
                Ok(iterator_object)
            })
            .map_err(|raised_error| NativeError::Pending(Box::new(raised_error)))
    }

    fn coerce_int_argument(
        &mut self,
        parameter_index: usize,
        parameter_name: &str,
    ) -> Result<i64, NativeError> {
        let argument_value = self.read_argument(parameter_index).resolve_reference();
        if let PhpValue::Int(int_value) = argument_value {
            return Ok(int_value);
        }
        let function_name = self.get_function_name();
        let argument_number = parameter_index + 1;
        let is_strict = self.is_caller_strict();
        if matches!(argument_value, PhpValue::Null) && !is_strict {
            self.report_diagnostic(
                DiagnosticLevel::Deprecated,
                format!(
                    "{function_name}(): Passing null to parameter #{argument_number} (${parameter_name}) of type int is deprecated"
                ),
            );
            return Ok(0);
        }
        let int_type = nphp_compiler::bytecode::TypeDecl {
            type_mask: nphp_compiler::bytecode::TypeDecl::INT_MASK,
            class_items: Vec::new(),
        };
        let type_scope = super::type_operation::TypeScope::from_frame(self.current_frame);
        let coerced_value = self
            .script_runner
            .coerce_to_type(
                Some(self.current_frame),
                &int_type,
                argument_value.clone(),
                &type_scope,
                is_strict,
            )
            .map_err(|raised_error| NativeError::Pending(Box::new(raised_error)))?;
        // The conversion's own deprecations ("Implicit conversion from
        // float ...") are reported at the call, as report_diagnostic() does.
        let call_line = self.current_frame.call_line;
        self.script_runner.active_unit_path = self.current_frame.call_path.clone();
        if let Err(raised_error) = self
            .script_runner
            .flush_diagnostic_items(call_line, Some(self.current_frame))
        {
            return Err(NativeError::Pending(Box::new(raised_error)));
        }
        match coerced_value {
            Some(PhpValue::Int(int_value)) => Ok(int_value),
            _ => Err(NativeError::create_type_error(format!(
                "{function_name}(): Argument #{argument_number} (${parameter_name}) must be of type int, {} given",
                super::object_operation::describe_value_type(&argument_value)
            ))),
        }
    }

    fn is_instance_of(&self, object_handle: &ObjectHandle, class_name: &str) -> bool {
        self.script_runner
            .get_object_class(object_handle)
            .ancestor_name_set
            .contains(class_name.to_ascii_lowercase().as_bytes())
    }

    fn find_class_name(&mut self, class_name: &str, can_autoload: bool) -> Option<PhpString> {
        if !can_autoload {
            return self
                .script_runner
                .find_class(class_name.as_bytes())
                .map(|runtime_class| runtime_class.class_name.clone());
        }
        match self
            .script_runner
            .find_or_autoload_class(Some(self.current_frame), class_name.as_bytes())
        {
            Ok(runtime_class) => {
                runtime_class.map(|runtime_class| runtime_class.class_name.clone())
            }
            Err(raised_error) => {
                if self.pending_error.is_none() {
                    self.pending_error = Some(raised_error);
                }
                None
            }
        }
    }

    fn read_constant(&mut self, constant_name: &str) -> Option<PhpValue> {
        self.script_runner.find_constant(constant_name.as_bytes())
    }

    fn read_ini_value(&self, setting_name: &str) -> Option<PhpString> {
        self.script_runner.read_any_ini_value(setting_name)
    }

    fn write_ini_value(&mut self, setting_name: &str, new_value: &PhpString) -> Option<PhpString> {
        self.script_runner
            .write_any_ini_value(setting_name, new_value)
    }

    fn get_extension_state(&mut self) -> &mut ExtensionStateMap {
        &mut self.script_runner.extension_registry.extension_state
    }

    fn get_engine_inspector(&mut self) -> &mut dyn EngineInspector {
        self
    }

    fn get_file_access(&self) -> Rc<dyn FileAccess> {
        self.script_runner.file_access.clone()
    }
}

impl EngineInspector for FrameNativeContext<'_, '_> {
    fn collect_extension_names(&self) -> Vec<String> {
        self.script_runner
            .extension_registry
            .extension_name_items
            .iter()
            .map(|extension_name| extension_name.to_string())
            .collect()
    }

    fn collect_ini_states(
        &self,
        extension_name: Option<&str>,
    ) -> Option<Vec<nphp_ext_api::IniState>> {
        let script_runner = &self.script_runner;
        let owner_filter = match extension_name {
            None => None,
            Some(extension_name) => {
                // The module registry is keyed by lower-case name.
                let is_loaded = script_runner
                    .extension_registry
                    .extension_name_items
                    .iter()
                    .any(|loaded_name| loaded_name.to_ascii_lowercase() == extension_name);
                if !is_loaded {
                    return None;
                }
                (extension_name != "core").then_some(extension_name)
            }
        };
        let mut state_items: Vec<nphp_ext_api::IniState> = script_runner
            .ini_store
            .directive_map
            .iter()
            .filter(|(_, ini_directive)| {
                owner_filter.is_none_or(|owner_name| ini_directive.owner_name == owner_name)
            })
            .map(|(setting_name, ini_directive)| nphp_ext_api::IniState {
                setting_name: setting_name.clone(),
                global_value: ini_directive.get_startup_value().cloned(),
                local_value: ini_directive.current_value.clone(),
                access_level: i64::from(ini_directive.access_level),
            })
            .collect();
        state_items.sort_by(|first_state, second_state| {
            first_state
                .setting_name
                .to_ascii_lowercase()
                .cmp(&second_state.setting_name.to_ascii_lowercase())
        });
        Some(state_items)
    }

    fn restore_ini_value(&mut self, setting_name: &str) {
        self.script_runner.restore_ini_value(setting_name);
    }

    fn read_configured_value(&self, setting_name: &str) -> Option<PhpString> {
        self.script_runner
            .vm_setting
            .configured_ini_items
            .iter()
            .rev()
            .find(|(configured_name, _)| configured_name == setting_name)
            .map(|(_, configured_value)| PhpString::from(configured_value.as_str()))
    }

    fn read_ini_file_paths(&self) -> (Option<String>, Vec<String>) {
        let vm_setting = self.script_runner.vm_setting;
        (
            vm_setting.loaded_ini_path.clone(),
            vm_setting.scanned_ini_path_items.clone(),
        )
    }

    fn find_class_relation(&self, class_name: &str) -> Option<ClassRelation> {
        let runtime_class = self.script_runner.find_class(class_name.as_bytes())?;
        let mut parent_name_items = Vec::new();
        let mut parent_class = runtime_class.parent_class.clone();
        while let Some(ancestor_class) = parent_class {
            parent_name_items.push(ancestor_class.class_name.clone());
            parent_class = ancestor_class.parent_class.clone();
        }
        Some(ClassRelation {
            parent_name_items,
            interface_name_items: runtime_class.interface_name_items.clone(),
            trait_name_items: runtime_class.trait_name_items.clone(),
        })
    }

    fn describe_class(
        &mut self,
        class_name: &[u8],
        can_autoload: bool,
    ) -> Result<Option<ClassDescription>, NativeError> {
        let class_name = class_name.strip_prefix(b"\\").unwrap_or(class_name);
        let runtime_class = if can_autoload {
            if self.pending_error.is_some() {
                return Err(Self::make_pending_marker());
            }
            self.script_runner
                .find_or_autoload_class(Some(self.current_frame), class_name)
                .map_err(|raised_error| NativeError::Pending(Box::new(raised_error)))?
        } else {
            self.script_runner.find_class(class_name)
        };
        Ok(runtime_class
            .map(|runtime_class| self.script_runner.describe_runtime_class(&runtime_class)))
    }

    fn describe_function(
        &mut self,
        function_target: &FunctionTarget,
    ) -> Option<FunctionDescription> {
        self.script_runner.describe_function_target(function_target)
    }

    fn describe_closure(&mut self, closure_object: &ObjectHandle) -> Option<ClosureDescription> {
        let native_payload = super::closure_operation::read_closure_data(closure_object)?;
        let closure_data = super::closure_operation::downcast_closure(&native_payload);
        let used_variable_items = match &closure_data.call_target {
            super::CallTarget::User(function_handle) => {
                let compiled_function = function_handle.get_function();
                closure_data
                    .captured_items
                    .borrow()
                    .iter()
                    .filter_map(|(variable_slot, captured_value)| {
                        compiled_function
                            .variable_name_items
                            .get(*variable_slot as usize)
                            .map(|variable_name| {
                                (PhpString::from(&variable_name[..]), captured_value.clone())
                            })
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        Some(ClosureDescription {
            bound_this: closure_data.bound_this.clone(),
            scope_class_name: closure_data
                .scope_class
                .as_ref()
                .map(|scope_class| scope_class.class_name.clone()),
            called_class_name: closure_data
                .called_class
                .as_ref()
                .map(|called_class| called_class.class_name.clone()),
            used_variable_items,
        })
    }

    fn describe_generator(
        &mut self,
        generator_object: &ObjectHandle,
    ) -> Option<GeneratorDescription> {
        self.script_runner
            .describe_generator_object(generator_object)
    }

    fn read_generator_trace(
        &mut self,
        generator_object: &ObjectHandle,
        trace_options: i64,
    ) -> PhpArray {
        self.script_runner
            .read_generator_trace_array(generator_object, trace_options)
    }

    fn describe_fiber(&mut self, fiber_object: &ObjectHandle) -> Option<FiberDescription> {
        self.script_runner
            .describe_fiber_object(self.current_frame, fiber_object)
    }

    fn read_fiber_trace(&mut self, fiber_object: &ObjectHandle, trace_options: i64) -> PhpArray {
        self.script_runner
            .read_fiber_trace_array(self.current_frame, fiber_object, trace_options)
    }

    fn describe_global_constant(
        &mut self,
        constant_name: &[u8],
    ) -> Option<GlobalConstantDescription> {
        self.script_runner
            .describe_global_constant_name(constant_name)
    }

    fn describe_extension(&mut self, extension_name: &str) -> Option<ExtensionDescription> {
        self.script_runner.describe_extension_name(extension_name)
    }

    fn make_lazy_object(
        &mut self,
        class_name: &[u8],
        existing_object: Option<&ObjectHandle>,
        lazy_kind: nphp_ext_api::LazyKind,
        initializer_value: PhpValue,
        option_bits: i64,
    ) -> Result<ObjectHandle, NativeError> {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let Some(runtime_class) = self.script_runner.find_class(class_name) else {
            return Err(NativeError::create_throw("Error", "Class not found"));
        };
        let make_result = self.script_runner.make_object_lazy(
            Some(self.current_frame),
            &runtime_class,
            existing_object,
            lazy_kind,
            initializer_value,
            option_bits,
        );
        make_result.map_err(|raised_error| NativeError::Pending(Box::new(raised_error)))
    }

    fn initialize_lazy_object(
        &mut self,
        object_handle: &ObjectHandle,
    ) -> Result<ObjectHandle, NativeError> {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        self.script_runner
            .initialize_lazy_object(Some(self.current_frame), object_handle)
            .map_err(|raised_error| NativeError::Pending(Box::new(raised_error)))
    }

    fn mark_lazy_initialized(&mut self, object_handle: &ObjectHandle) -> ObjectHandle {
        self.script_runner.mark_lazy_initialized(object_handle)
    }

    fn is_lazy_property(
        &mut self,
        object_handle: &ObjectHandle,
        class_name: &[u8],
        property_name: &[u8],
    ) -> bool {
        let target_object = ScriptRunner::find_proxy_target(object_handle);
        self.script_runner
            .find_object_property(&target_object, class_name, property_name)
            .is_some_and(|runtime_property| target_object.is_lazy_key(&runtime_property.table_key))
    }

    fn settle_lazy_property(
        &mut self,
        object_handle: &ObjectHandle,
        class_name: &[u8],
        property_name: &[u8],
        new_value: Option<PhpValue>,
    ) -> Result<(), NativeError> {
        let target_object = ScriptRunner::find_proxy_target(object_handle);
        let Some(runtime_property) =
            self.script_runner
                .find_object_property(&target_object, class_name, property_name)
        else {
            return Ok(());
        };
        let table_key = runtime_property.table_key.clone();
        let was_lazy = target_object.is_lazy_key(&table_key);
        let Some(new_value) = new_value else {
            // skipLazyInitialization(): the default, for a lazy property only.
            if was_lazy {
                let default_value = self
                    .script_runner
                    .get_object_class(&target_object)
                    .default_table
                    .borrow()
                    .as_ref()
                    .and_then(|default_table| {
                        default_table
                            .get_value(&ArrayKey::String(table_key.clone()))
                            .cloned()
                    })
                    .unwrap_or(PhpValue::Uninitialized);
                self.script_runner
                    .settle_lazy_property(&target_object, &table_key, default_value);
            }
            return Ok(());
        };
        // setRawValueWithoutLazyInitialization(): written past the hooks,
        // as the property's class writes it, with the property no longer
        // lazy (again lazy if the write fails).
        let had_slot = target_object.read_property(&table_key).is_some();
        if was_lazy {
            target_object.remove_lazy_key(&table_key);
            if !had_slot {
                target_object.write_property(table_key.clone(), PhpValue::Uninitialized);
            }
        }
        let write_result = self.write_scoped_property(
            &target_object,
            runtime_property.declaring_class_name.get_byte_slice(),
            property_name,
            new_value,
            true,
        );
        if was_lazy {
            if write_result.is_err()
                && matches!(
                    target_object.read_property(&table_key),
                    Some(PhpValue::Uninitialized)
                )
            {
                if !had_slot {
                    let removed_value = target_object.remove_property(&table_key);
                    drop(removed_value);
                }
                ScriptRunner::restore_lazy_key(&target_object, &table_key);
            } else if let Some(nphp_ext_api::LazyState::Uninitialized { lazy_key_items, .. }) =
                target_object.get_lazy_state()
                && lazy_key_items.is_empty()
            {
                target_object.set_lazy_state(None);
            }
        }
        write_result
    }

    fn describe_property(
        &mut self,
        class_name: &[u8],
        property_name: &[u8],
    ) -> Option<PropertyDescription> {
        let runtime_class = self.script_runner.find_class(class_name)?;
        self.script_runner
            .describe_class_property(&runtime_class, property_name)
    }

    fn describe_constant(
        &mut self,
        class_name: &[u8],
        constant_name: &[u8],
    ) -> Option<ConstantDescription> {
        let runtime_class = self.script_runner.find_class(class_name)?;
        self.script_runner
            .describe_class_constant(&runtime_class, constant_name)
    }

    fn evaluate_parameter_default(
        &mut self,
        function_target: &FunctionTarget,
        parameter_index: usize,
    ) -> NativeResult {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let call_line = self.current_frame.call_line;
        match self.script_runner.evaluate_target_default(
            self.current_frame,
            function_target,
            parameter_index,
            call_line,
        ) {
            Ok(Some(default_value)) => Ok(default_value),
            Ok(None) => Ok(PhpValue::Null),
            Err(raised_error) => Err(NativeError::Pending(Box::new(raised_error))),
        }
    }

    fn read_constant_value(&mut self, class_name: &[u8], constant_name: &[u8]) -> NativeResult {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let Some(runtime_class) = self.script_runner.find_class(class_name) else {
            return Ok(PhpValue::Null);
        };
        let declaring_class = runtime_class
            .constant_map
            .get(constant_name)
            .and_then(|runtime_constant| {
                self.script_runner
                    .find_class(runtime_constant.declaring_class_name.get_byte_slice())
            })
            .unwrap_or_else(|| runtime_class.clone());
        let call_line = self.current_frame.call_line;
        let reference_text = format!(
            "{}::{}",
            runtime_class.get_name_text(),
            String::from_utf8_lossy(constant_name)
        );
        let read_result = self.script_runner.run_in_class_scope(
            self.current_frame,
            declaring_class,
            |script_runner, current_frame| {
                script_runner.read_class_constant(
                    current_frame,
                    &runtime_class,
                    constant_name,
                    &reference_text,
                    call_line,
                )
            },
        );
        self.take_call_result(read_result)
    }

    fn read_scoped_property(
        &mut self,
        object_handle: &ObjectHandle,
        scope_class: &[u8],
        property_name: &[u8],
        bypass_hooks: bool,
    ) -> NativeResult {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let scope_class = self
            .script_runner
            .find_class(scope_class)
            .unwrap_or_else(|| self.script_runner.get_object_class(object_handle));
        let call_line = self.current_frame.call_line;
        let object_value = PhpValue::Object(object_handle.clone());
        let property_name = PhpString::from(property_name);
        let read_result = self.script_runner.run_in_class_scope(
            self.current_frame,
            scope_class,
            |script_runner, current_frame| {
                run_bypassing_hooks(
                    current_frame,
                    bypass_hooks.then_some((object_handle, &property_name)),
                    |current_frame| {
                        script_runner.read_object_property(
                            current_frame,
                            &object_value,
                            &property_name,
                            super::FetchMode::Read,
                            call_line,
                        )
                    },
                )
            },
        );
        self.take_call_result(read_result)
    }

    fn write_scoped_property(
        &mut self,
        object_handle: &ObjectHandle,
        scope_class: &[u8],
        property_name: &[u8],
        new_value: PhpValue,
        bypass_hooks: bool,
    ) -> Result<(), NativeError> {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let scope_class = self
            .script_runner
            .find_class(scope_class)
            .unwrap_or_else(|| self.script_runner.get_object_class(object_handle));
        let call_line = self.current_frame.call_line;
        let object_value = PhpValue::Object(object_handle.clone());
        let property_name = PhpString::from(property_name);
        let write_result = self.script_runner.run_in_class_scope(
            self.current_frame,
            scope_class,
            |script_runner, current_frame| {
                run_bypassing_hooks(
                    current_frame,
                    bypass_hooks.then_some((object_handle, &property_name)),
                    |current_frame| {
                        script_runner.write_object_property(
                            current_frame,
                            &object_value,
                            &property_name,
                            new_value,
                            call_line,
                        )
                    },
                )
            },
        );
        self.take_call_result(write_result).map(|_| ())
    }

    fn check_property_initialized(
        &mut self,
        object_handle: &ObjectHandle,
        scope_class: &[u8],
        property_name: &[u8],
    ) -> Result<bool, NativeError> {
        let scope_class = self
            .script_runner
            .find_class(scope_class)
            .unwrap_or_else(|| self.script_runner.get_object_class(object_handle));
        Ok(self.script_runner.check_object_property_initialized(
            object_handle,
            &scope_class,
            property_name,
        ))
    }

    fn read_static_property(&mut self, class_name: &[u8], property_name: &[u8]) -> NativeResult {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let Some(runtime_class) = self.script_runner.find_class(class_name) else {
            return Ok(PhpValue::Null);
        };
        let call_line = self.current_frame.call_line;
        match self.script_runner.find_reflected_static(
            self.current_frame,
            &runtime_class,
            property_name,
            call_line,
        ) {
            Ok(Some(static_property)) => Ok(static_property.value_cell.borrow().get_value()),
            Ok(None) => Ok(PhpValue::Null),
            Err(raised_error) => Err(NativeError::Pending(Box::new(raised_error))),
        }
    }

    fn write_static_property(
        &mut self,
        class_name: &[u8],
        property_name: &[u8],
        new_value: PhpValue,
    ) -> Result<(), NativeError> {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let Some(runtime_class) = self.script_runner.find_class(class_name) else {
            return Ok(());
        };
        let call_line = self.current_frame.call_line;
        let is_strict = self.is_caller_strict();
        self.script_runner
            .write_reflected_static(
                self.current_frame,
                &runtime_class,
                property_name,
                new_value,
                is_strict,
                call_line,
            )
            .map(|_| ())
            .map_err(|raised_error| NativeError::Pending(Box::new(raised_error)))
    }

    fn call_function_target(
        &mut self,
        function_target: &FunctionTarget,
        this_object: Option<ObjectHandle>,
        argument_array: &PhpArray,
    ) -> NativeResult {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let call_line = self.current_frame.call_line;
        self.script_runner.active_unit_path = self.current_frame.call_path.clone();
        let call_result = self.script_runner.call_resolved_target(
            self.current_frame,
            function_target,
            this_object,
            argument_array,
            call_line,
        );
        self.take_call_result(call_result)
    }

    fn make_target_closure(
        &mut self,
        function_target: &FunctionTarget,
        this_object: Option<ObjectHandle>,
    ) -> NativeResult {
        Ok(self
            .script_runner
            .make_resolved_closure(function_target, this_object)
            .unwrap_or(PhpValue::Null))
    }

    fn evaluate_attribute_arguments(
        &mut self,
        attribute_description: &nphp_ext_api::AttributeDescription,
    ) -> Result<PhpArray, NativeError> {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let call_line = self.current_frame.call_line;
        self.script_runner
            .evaluate_attribute_arguments(self.current_frame, attribute_description, call_line)
            .map_err(|raised_error| NativeError::Pending(Box::new(raised_error)))
    }

    fn call_from_attribute(
        &mut self,
        attribute_description: &nphp_ext_api::AttributeDescription,
        function_target: &FunctionTarget,
        this_object: Option<ObjectHandle>,
        argument_array: &PhpArray,
    ) -> NativeResult {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let call_result = self.script_runner.call_from_attribute(
            self.current_frame,
            attribute_description,
            function_target,
            this_object,
            argument_array,
        );
        self.take_call_result(call_result)
    }

    fn read_static_variables(&mut self, function_target: &FunctionTarget) -> PhpArray {
        let mut variable_items = PhpArray::create_empty();
        if let FunctionTarget::ClosureObject(closure_object) = function_target
            && let Some(closure_description) = self.describe_closure(closure_object)
        {
            for (variable_name, captured_value) in closure_description.used_variable_items {
                variable_items.set_value(ArrayKey::String(variable_name), captured_value);
            }
        }
        for (variable_name, static_value) in
            self.script_runner.collect_static_variables(function_target)
        {
            variable_items.set_value(ArrayKey::String(variable_name), static_value);
        }
        variable_items
    }

    fn read_default_properties(&mut self, class_name: &[u8]) -> Result<PhpArray, NativeError> {
        if self.pending_error.is_some() {
            return Err(Self::make_pending_marker());
        }
        let Some(runtime_class) = self.script_runner.find_class(class_name) else {
            return Ok(PhpArray::create_empty());
        };
        let call_line = self.current_frame.call_line;
        self.script_runner
            .collect_default_properties(self.current_frame, &runtime_class, call_line)
            .map_err(|raised_error| NativeError::Pending(Box::new(raised_error)))
    }
}

/// Runs `body` as if inside the property's own hook (`getRawValue()`,
/// `setRawValue()`): the stored value is read and written directly.
fn run_bypassing_hooks<ResultType>(
    current_frame: &mut CallFrame,
    hook_owner: Option<(&ObjectHandle, &PhpString)>,
    body: impl FnOnce(&mut CallFrame) -> ResultType,
) -> ResultType {
    let Some((object_handle, property_name)) = hook_owner else {
        return body(current_frame);
    };
    let saved_hook = current_frame
        .hook_property_name
        .replace(property_name.clone());
    let saved_this = current_frame.this_object.replace(object_handle.clone());
    let body_result = body(current_frame);
    current_frame.hook_property_name = saved_hook;
    current_frame.this_object = saved_this;
    body_result
}
