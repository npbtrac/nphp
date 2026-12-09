//! Running compiled bytecode.
//!
//! The VM keeps a stack of frames, one per running function: its variable
//! slots, its temporaries and its constants. The call stack is data, not
//! Rust recursion, so deep PHP recursion can't overflow the Rust stack.
//!
//! The VM runs the top frame's instructions in order, following jumps. A
//! call pushes a new frame; `return` pops it and hands the value back to
//! the caller. The script ends when the bottom frame (the file's top
//! level) returns, when it calls `exit`, or when an exception nobody
//! catches stops it.

mod array_access_operation;
mod class_registry;
mod closure_operation;
mod cycle_collection;
mod dynamic_operation;
mod engine_function;
mod exception_operation;
mod execution_reflection;
mod fiber_operation;
mod frame_pool;
mod generator_operation;
mod ini_directive;
pub use ini_directive::{INI_PERDIR, find_access_level, is_engine_setting};
mod introspection_function;
mod lazy_object_operation;
mod native_extension;
mod object_operation;
mod reflection_support;
pub mod request_variable;
mod signature_check;
mod type_operation;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use nphp_compiler::bytecode::{
    BinaryOperator, CastTarget, CompiledFunction, CompiledScript, ConstantValue, DimensionKey,
    ElementPath, FetchMode, IncludeKind, Instruction, Operand, ParameterInfo, PathRoot,
    ReferenceSource, StepKind, StoreTarget, ValueSource,
};
use nphp_ext_api::FileAccess;
use nphp_runtime::fast_hash::FastHashMap;
use nphp_runtime::float_format::format_float_with_zero_fraction;
use nphp_runtime::value_conversion::{convert_to_bool, convert_to_float, convert_to_int};
use nphp_runtime::{
    ArrayKey, DiagnosticLevel, ObjectHandle, PhpArray, PhpReference, PhpString, PhpValue,
    RuntimeDiagnostic,
};

use crate::builtin_registry::{
    BuiltinFunction, count_array_elements, find_builtin_constant, find_builtin_function,
    format_var_dump,
};
use crate::element_access::{
    PathElement, PathKey, assign_string_offset, convert_to_array_key, fetch_dimension,
    make_undefined_key_warning,
};
use crate::error_output::{VmSetting, get_level_bit};
use crate::value_operation::{
    ThrownError, compute_binary_operation, compute_unary_operation, convert_operand_to_string,
    step_value,
};
use array_access_operation::ObjectPathMode;
use class_registry::RuntimeClass;
use exception_operation::{PendingAction, TraceEntry};
use object_operation::{MagicGuardKind, ResolvedRoot, RootPurpose};

/// How a script ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunOutcome {
    /// The process exit code: 0 normally, the `exit()` status, or 255
    /// after an uncaught exception or a fatal error.
    pub exit_code: u8,
    /// Whether the main script returned `false`.
    pub returned_false: bool,
}

/// Runs a compiled script, writing its output to `standard_output` and
/// error messages where `display_errors` says. Files are read from and
/// written to the disk.
pub fn run_script(
    compiled_script: Arc<CompiledScript>,
    script_path: &str,
    vm_setting: &VmSetting,
    standard_output: &mut dyn Write,
) -> RunOutcome {
    run_script_with_file_access(
        compiled_script,
        script_path,
        vm_setting,
        standard_output,
        Rc::new(nphp_ext_api::DiskFileAccess),
    )
}

/// [`run_script`] on another file tree: `include`, `require` and every
/// file function go through `file_access`.
pub fn run_script_with_file_access(
    compiled_script: Arc<CompiledScript>,
    script_path: &str,
    vm_setting: &VmSetting,
    standard_output: &mut dyn Write,
    file_access: Rc<dyn FileAccess>,
) -> RunOutcome {
    nphp_ext_api::remember_stack_base();
    // Each request numbers its resources from 1.
    nphp_runtime::php_resource::reset_empty_resource_store();
    let mut script_runner = ScriptRunner {
        vm_setting,
        file_access,
        active_unit_path: Rc::from(script_path),
        loaded_unit_items: vec![compiled_script.clone()],
        loaded_unit_set: std::collections::HashSet::from([Arc::as_ptr(&compiled_script) as usize]),
        reused_unit_map: std::collections::HashMap::new(),
        included_path_set: std::collections::HashSet::from([std::path::PathBuf::from(script_path)]),
        included_path_items: vec![std::path::PathBuf::from(script_path)],
        standard_output,
        engine_state: engine_function::EngineState::create_state(vm_setting.error_reporting),
        runtime_setting: vm_setting.runtime_setting,
        diagnostic_items: Vec::new(),
        is_reflection_read: false,
        frame_items: Vec::new(),
        function_map: FastHashMap::default(),
        global_slot_map: FastHashMap::default(),
        constant_map: FastHashMap::default(),
        function_cache_map: FunctionCacheMap::default(),
        static_cell_map: FastHashMap::default(),
        class_items: Vec::new(),
        class_map: FastHashMap::default(),
        class_alias_items: Vec::new(),
        exact_class_map: FastHashMap::default(),
        magic_guard_set: HashSet::new(),
        source_class_map: FastHashMap::default(),
        anonymous_class_count: 0,
        closure_count: 0,
        cloning_object_set: HashSet::new(),
        property_step_word: None,
        generator_resume_entry: None,
        generator_chain_buffer_items: Vec::new(),
        autoloader_items: Vec::new(),
        autoloading_name_set: HashSet::new(),
        fiber_context_items: Vec::new(),
        nested_run_depth: 0,
        graceful_exit_id: None,
        returned_reference: None,
        nested_resume_entry: None,
        error_source_entry: None,
        fatal_error_type: engine_function::E_COMPILE_ERROR,
        extension_registry: native_extension::ExtensionRegistry::default(),
        running_line: 0,
        deprecated_constant_map: HashMap::new(),
        constant_origin_map: HashMap::new(),
        pending_superglobal_map: HashMap::new(),
        ini_store: ini_directive::IniStore::create_store(&vm_setting.configured_ini_items),
        is_main_false: false,
        has_limit_error: false,
        frame_pool: frame_pool::FramePool::default(),
    };
    nphp_runtime::cycle_collector::reset_request_collector(
        script_runner.is_ini_flag_on("zend.enable_gc"),
    );
    script_runner.register_standard_class();
    script_runner.register_throwable_classes();
    script_runner.load_extension_items();
    script_runner.define_standard_streams();
    let sapi_key = normalize_constant_name(b"PHP_SAPI");
    if script_runner.constant_map.contains_key(&sapi_key) {
        script_runner.constant_map.insert(
            sapi_key,
            PhpValue::from(vm_setting.sapi_request.sapi_name.as_str()),
        );
    }
    if let Some(php_binary) = &vm_setting.php_binary {
        let constant_key = normalize_constant_name(b"PHP_BINARY");
        if script_runner.constant_map.contains_key(&constant_key) {
            script_runner
                .constant_map
                .insert(constant_key, PhpValue::from(php_binary.as_str()));
        }
    }
    for compile_diagnostic in &compiled_script.compile_diagnostic_items {
        let diagnostic_level = if compile_diagnostic.is_deprecation {
            DiagnosticLevel::Deprecated
        } else {
            DiagnosticLevel::Warning
        };
        let _ = script_runner.report_runtime_error(
            get_level_bit(diagnostic_level),
            &compile_diagnostic.diagnostic_message,
            compile_diagnostic.line_number,
            None,
        );
    }
    let main_path: Rc<str> = Rc::from(script_path);
    for function_index in &compiled_script.early_function_items {
        let function_handle = FunctionHandle::create_handle(
            compiled_script.clone(),
            Some(*function_index),
            main_path.clone(),
        );
        let lower_name = function_handle
            .get_function()
            .function_name
            .to_ascii_lowercase();
        script_runner
            .function_map
            .insert(lower_name, function_handle);
    }
    let early_class_result = script_runner.declare_early_class_items(&compiled_script, &main_path);
    let mut main_frame = script_runner.create_frame(
        FunctionHandle::create_handle(compiled_script, None, main_path.clone()),
        None,
        main_path,
        0,
        Vec::new(),
    );
    main_frame.is_global_scope = true;
    // `auto_prepend_file` runs first, in the script's global scope.
    let prepend_result = script_runner.prepare_prepend_frame(&mut main_frame);
    script_runner.frame_items.push(main_frame);
    let early_class_result = match prepend_result {
        Ok(Some(prepend_frame)) => {
            script_runner.frame_items.push(Box::new(prepend_frame));
            early_class_result
        }
        Ok(None) => early_class_result,
        Err(raised_error) => Err(raised_error),
    };
    // `memory_limit` counts what the request allocates from here on: the
    // extensions loaded above are php-src's persistent memory.
    nphp_runtime::allocation_counter::begin_request_accounting(
        script_runner.read_memory_limit_setting(),
    );
    // `max_execution_time` counts from here (php-src's
    // `php_request_startup()`).
    crate::execution_timer::arm_execution_timer(script_runner.read_timeout_setting());
    // SAFETY: `script_runner` stays in place until the end of this
    // function, which clears the pointers (`end_request_accounting()`);
    // the path and the line are only ever replaced whole.
    unsafe {
        nphp_runtime::allocation_counter::publish_running_position(
            &script_runner.active_unit_path,
            &script_runner.running_line,
        );
    }
    script_runner.start_default_output_buffer();
    script_runner.define_request_variable_items();
    let mut run_stop = match early_class_result {
        Ok(()) => script_runner.run_frame_stack(),
        Err(raised_error) => match raised_error.stop_reason {
            Some(run_stop) => *run_stop,
            None => RunStop::Returned,
        },
    };
    // PHP's request shutdown: the error that stopped the script is shown,
    // the shutdown functions run, the global objects are destroyed (not
    // after a fatal error), then the output buffers are flushed.
    let mut exit_code = script_runner.show_run_stop(&run_stop);
    let mut can_destroy = matches!(
        run_stop,
        RunStop::Returned | RunStop::Exited(_) | RunStop::Thrown(_)
    );
    if !matches!(run_stop, RunStop::Unsupported(_) | RunStop::OutputClosed)
        && let Some(shutdown_stop) = script_runner.run_shutdown_functions()
    {
        exit_code = script_runner.show_run_stop(&shutdown_stop);
        can_destroy &= matches!(shutdown_stop, RunStop::Returned | RunStop::Exited(_));
        run_stop = shutdown_stop;
    }
    let mut can_release = can_destroy;
    if can_destroy && let Some(destructor_stop) = script_runner.run_shutdown_destructors() {
        can_release = false;
        let destructor_code = script_runner.show_run_stop(&destructor_stop);
        if !matches!(destructor_stop, RunStop::Returned) {
            exit_code = destructor_code;
        }
    }
    if !matches!(run_stop, RunStop::Unsupported(_)) {
        script_runner.flush_output_buffers();
    }
    // Then the extensions' own end of the request (php-src's `RSHUTDOWN`:
    // the session is written), whatever stopped the script, while the
    // globals still hold what the destructors left.
    if !matches!(run_stop, RunStop::Unsupported(_) | RunStop::OutputClosed)
        && let Some(shutdown_stop) = script_runner.run_request_shutdown_handlers()
    {
        let shutdown_code = script_runner.show_run_stop(&shutdown_stop);
        if !matches!(shutdown_stop, RunStop::Returned) {
            exit_code = shutdown_code;
        }
        script_runner.flush_output_buffers();
    }
    // php-src's `php_output_deactivate()` sends the headers: a header
    // callback no output ran runs now.
    if let Some(callback_stop) = script_runner.run_final_header_callback() {
        let callback_code = script_runner.show_run_stop(&callback_stop);
        if !matches!(callback_stop, RunStop::Returned) {
            exit_code = callback_code;
        }
        script_runner.flush_output_buffers();
    }
    if can_release && let Some(release_stop) = script_runner.release_request_items() {
        let release_code = script_runner.show_run_stop(&release_stop);
        if !matches!(release_stop, RunStop::Returned) {
            exit_code = release_code;
        }
    }
    if can_release && !matches!(run_stop, RunStop::Unsupported(_)) {
        script_runner.flush_output_buffers();
    }
    if let RunStop::Unsupported(message_text) = &run_stop {
        let _ = script_runner.standard_output.flush();
        eprintln!("{message_text}");
    }
    let _ = script_runner.standard_output.flush();
    crate::execution_timer::disarm_execution_timer();
    nphp_runtime::allocation_counter::end_request_accounting();
    RunOutcome {
        exit_code,
        returned_false: script_runner.is_main_false,
    }
}

/// A compiled function: the script it belongs to, and which function
/// (`None` for the script's top level). Cloning one (on every call) only
/// counts a reference: the unit is shared through an `Rc`, not counted
/// atomically.
#[derive(Clone)]
struct FunctionHandle {
    unit_handle: Rc<UnitHandle>,
    function_index: Option<u32>,
}

/// A loaded unit: its compiled script and the path it was loaded from.
struct UnitHandle {
    compiled_script: Arc<CompiledScript>,
    /// The path of the file the unit was compiled from (`__FILE__`, and
    /// the file named in messages).
    unit_path: Rc<str>,
    /// Each function's [`FunctionCache`] (by function index plus one; 0
    /// is the top level), so a call finds it without a hash lookup. Weak:
    /// the request's `function_cache_map` owns them, and a cache holds
    /// call targets that point back at units.
    function_cache_items: RefCell<Vec<Weak<FunctionCache>>>,
}

impl Drop for UnitHandle {
    fn drop(&mut self) {
        show_engine_cache(self.function_cache_items.get_mut());
    }
}

/// What the calls of one function need during a request, made at its
/// first call (see [`ScriptRunner::find_function_cache`]).
struct FunctionCache {
    /// The function's constants as runtime values.
    constant_value_items: Vec<PhpValue>,
    /// See [`CompiledFunction::read_release_table`].
    release_table: ReleaseTable,
    /// For a function of an extension's stub: the extension.
    extension_module: Option<&'static nphp_ext_api::ExtensionModule>,
    /// What each `InitCall` found, by instruction index (php-src's
    /// run-time cache: once found, a call site keeps calling the same
    /// function). Empty until the first call is found.
    call_target_items: RefCell<Vec<Option<CallTarget>>>,
}

impl Drop for FunctionCache {
    fn drop(&mut self) {
        show_engine_cache(self.call_target_items.get_mut());
    }
}

/// The engine's lookup caches (a unit's function caches, a function's
/// call targets) don't count in `memory_get_usage()`, as php-src's
/// run-time cache doesn't: a script measuring its memory around a loop
/// sees no change from the first call of a function. Hides what a cache
/// grew by since it had `old_capacity` entries.
fn hide_engine_cache<T>(cache_items: &Vec<T>, old_capacity: usize) {
    let grown_count = cache_items.capacity().saturating_sub(old_capacity);
    nphp_runtime::allocation_counter::hide_kept_memory(grown_count * std::mem::size_of::<T>());
}

/// Counts a cache [`hide_engine_cache`] hid again, before it is freed.
fn show_engine_cache<T>(cache_items: &Vec<T>) {
    nphp_runtime::allocation_counter::show_kept_memory(
        cache_items.capacity() * std::mem::size_of::<T>(),
    );
}

/// The request's [`FunctionCache`]s, by function. Like the caches inside
/// them, they don't count in `memory_get_usage()`: what the map and a new
/// cache take is hidden when the cache is made (the map's growth lands on
/// whichever first call needs it, so counting it would show a script
/// measuring a loop a change from an unrelated call), and counted again
/// before they are freed.
#[derive(Default)]
struct FunctionCacheMap {
    cache_map: FastHashMap<(usize, u32), Rc<FunctionCache>>,
    hidden_size: usize,
}

impl Drop for FunctionCacheMap {
    fn drop(&mut self) {
        nphp_runtime::allocation_counter::show_kept_memory(self.hidden_size);
    }
}

impl FunctionCacheMap {
    /// The function's cache, made by `create_cache` if it has none yet.
    fn find_or_create_cache(
        &mut self,
        cache_key: (usize, u32),
        create_cache: impl FnOnce() -> FunctionCache,
    ) -> Rc<FunctionCache> {
        if let Some(function_cache) = self.cache_map.get(&cache_key) {
            return function_cache.clone();
        }
        let size_before = nphp_runtime::allocation_counter::read_allocated_size();
        let function_cache = Rc::new(create_cache());
        self.cache_map.insert(cache_key, function_cache.clone());
        if let (Some(size_before), Some(size_after)) = (
            size_before,
            nphp_runtime::allocation_counter::read_allocated_size(),
        ) {
            let grown_size = size_after.saturating_sub(size_before);
            nphp_runtime::allocation_counter::hide_kept_memory(grown_size);
            self.hidden_size += grown_size;
        }
        function_cache
    }
}

impl std::ops::Deref for FunctionHandle {
    type Target = UnitHandle;

    fn deref(&self) -> &UnitHandle {
        &self.unit_handle
    }
}

impl FunctionHandle {
    fn create_handle(
        compiled_script: Arc<CompiledScript>,
        function_index: Option<u32>,
        unit_path: Rc<str>,
    ) -> Self {
        Self {
            unit_handle: Rc::new(UnitHandle {
                compiled_script,
                unit_path,
                function_cache_items: RefCell::new(Vec::new()),
            }),
            function_index,
        }
    }

    /// Another function of the same unit.
    fn create_sibling(&self, function_index: Option<u32>) -> Self {
        Self {
            unit_handle: self.unit_handle.clone(),
            function_index,
        }
    }

    fn get_function(&self) -> &CompiledFunction {
        match self.function_index {
            Some(function_index) => &self.compiled_script.function_items[function_index as usize],
            None => &self.compiled_script.main_function,
        }
    }

    /// The function's cache, if the unit has noted it.
    fn find_noted_cache(&self) -> Option<Rc<FunctionCache>> {
        let cache_index = self
            .function_index
            .map_or(0, |function_index| function_index as usize + 1);
        self.function_cache_items
            .borrow()
            .get(cache_index)
            .and_then(Weak::upgrade)
    }

    /// Notes the function's cache in the unit.
    fn note_function_cache(&self, function_cache: &Rc<FunctionCache>) {
        let cache_index = self
            .function_index
            .map_or(0, |function_index| function_index as usize + 1);
        let mut function_cache_items = self.function_cache_items.borrow_mut();
        if function_cache_items.len() <= cache_index {
            let old_capacity = function_cache_items.capacity();
            function_cache_items.resize(self.compiled_script.function_items.len() + 1, Weak::new());
            hide_engine_cache(&function_cache_items, old_capacity);
        }
        function_cache_items[cache_index] = Rc::downgrade(function_cache);
    }

    /// A key that identifies the function for caches.
    fn get_cache_key(&self) -> (usize, u32) {
        (
            Arc::as_ptr(&self.compiled_script) as usize,
            self.function_index.unwrap_or(u32::MAX),
        )
    }
}

/// The reference a function that returns by reference gave back.
struct ReturnedReference {
    /// How many frames were on the stack (the caller's included) when it
    /// returned.
    frame_depth: usize,
    /// The caller's result slot; `None` for a call made by the engine
    /// (`offsetGet()`).
    return_slot: Option<u32>,
    reference_cell: PhpReference,
}

/// Why the script stopped running.
enum RunStop {
    Returned,
    Exited(u8),
    /// An uncaught exception, with its full message.
    Thrown(String),
    /// A fatal error that isn't an exception, and its line.
    Fatal(String, u32, String, Rc<str>),
    /// The script uses something nphp can't run yet (found while
    /// compiling an included file): the message for standard error.
    Unsupported(String),
    /// Writing output failed (the reader went away).
    OutputClosed,
    /// A call run by [`ScriptRunner::run_nested_call`] returned this value.
    BoundaryReturned(PhpValue),
    /// A generator's frame stopped at `yield`, with the key (none for an
    /// automatic one) and value.
    BoundaryYielded(Box<CallFrame>, Option<PhpValue>, PhpValue),
    /// A generator's frame reached `yield from` with this source.
    BoundaryDelegated(Box<CallFrame>, PhpValue),
    /// `Fiber::suspend()` with this value: the fiber's frames are on top of
    /// the stack, the caller of `suspend()` past its call.
    FiberSuspended(PhpValue),
    /// An exception left a call run by [`ScriptRunner::run_nested_call`].
    BoundaryThrown(ObjectHandle),
}

/// How a call starts (see [`ScriptRunner::prepare_call`]).
enum CallStart {
    /// A built-in function ran; `None` when the output is gone.
    Value(Option<PhpValue>),
    Frame(Box<CallFrame>),
    /// The frame, and an error raised inside it at this line.
    FrameWithError(Box<CallFrame>, RaisedError, u32),
}

/// The object and classes a method call runs with.
struct MethodContext {
    /// `$this`; none for a static method.
    this_object: Option<ObjectHandle>,
    /// The class that declares the method (`self`, visibility).
    scope_class: Rc<RuntimeClass>,
    /// The class it was called on (`static`).
    static_class: Rc<RuntimeClass>,
    /// Whose `static $x` variables the method uses.
    static_scope_id: u32,
    /// For a property hook: the property's name.
    hook_property_name: Option<PhpString>,
}

/// What a call goes to.
#[derive(Clone)]
enum CallTarget {
    User(FunctionHandle),
    Builtin(BuiltinFunction),
    /// `new A(...)` for a class without a constructor: the arguments are
    /// evaluated, then dropped.
    Discard,
    /// `parent::$name::get()` / `set($value)` when the parent property has
    /// no hook: the stored value of `$this`, under this table key.
    StoredProperty {
        table_key: PhpString,
        is_set: bool,
    },
}

/// A call whose arguments are being sent.
/// Where a global constant comes from (`ReflectionConstant`).
struct ConstantOrigin {
    /// The name as declared.
    declared_name: PhpString,
    /// Its position among the constants declared so far (an extension
    /// lists its constants in this order).
    declaration_index: usize,
    /// The file that declared it (user code: `const` or `define()`).
    file_path: Option<Rc<str>>,
    /// The extension that declares it.
    extension_name: Option<&'static str>,
    /// For a `const` with attributes: its file's top level and the
    /// attributes.
    attribute_source: Option<(FunctionHandle, Vec<nphp_compiler::bytecode::AttributeInfo>)>,
}

/// Who makes a call: the file named in "passed in ... on line ..." and
/// warnings, its `strict_types`, and whether it is a built-in function
/// calling PHP code (a callback), whose errors name no caller line.
pub(super) struct CallerInfo {
    pub(super) caller_path: Rc<str>,
    pub(super) is_caller_strict: bool,
    pub(super) is_internal_caller: bool,
}

struct PendingCall {
    call_target: CallTarget,
    /// The name as written in the call, for messages (shared with the
    /// constant it comes from: no copy per call).
    display_name: PhpString,
    positional_items: Vec<PhpValue>,
    named_items: Vec<(Box<[u8]>, PhpValue)>,
    /// For a method call.
    method_context: Option<MethodContext>,
    /// For a call that went to `__call` or `__callStatic`: the method
    /// name that was called.
    magic_name: Option<PhpString>,
    /// For a closure: the variables it captured, by slot.
    captured_items: Vec<(u32, PhpValue)>,
    /// For a closure: its name (`{closure:/path/file.php:3}`), used in
    /// messages and stack traces instead of the function's own name.
    function_label: Option<Rc<str>>,
}

/// One running function.
struct CallFrame {
    function_handle: FunctionHandle,
    instruction_index: usize,
    /// The variables. A frame running an included file uses its
    /// includer's variables (moved here while it runs), through
    /// `slot_translation`.
    variable_slot_items: Vec<Option<PhpValue>>,
    /// The name of each entry of `variable_slot_items`, built when first
    /// needed (by `include` and `global`).
    slot_name_items: Option<Vec<Box<[u8]>>>,
    /// For a frame running an included file: the index in
    /// `variable_slot_items` of each of the unit's own variable slots.
    slot_translation: Option<Vec<u32>>,
    /// Whether the variables are the global scope (the main script, or a
    /// file it included at the top level).
    is_global_scope: bool,
    /// The file and line the frame was called from, for stack traces.
    call_path: Rc<str>,
    /// For a frame running an included file: the include keyword and the
    /// path, which stack traces show as `include('/path/file.php')`.
    include_label: Option<(&'static str, PhpValue)>,
    temporary_slot_items: Vec<PhpValue>,
    /// The function's constants, and for each instruction the temporaries
    /// it reads for the last time (see [`CompiledFunction::read_release_table`]): emptied
    /// once it has run, so the values they held go when PHP frees them.
    function_cache: Rc<FunctionCache>,
    pending_call_items: Vec<PendingCall>,
    /// The `new` expressions whose constructor hasn't returned yet: the
    /// temporary holding the object, and how many calls were pending once
    /// its constructor call was (php-src's `ZEND_LIVE_NEW` ranges). An
    /// exception that leaves them frees the object without its
    /// destructor.
    constructing_slot_items: Vec<(u32, usize)>,
    /// The frame runs a constructor called by `new` in its caller.
    is_constructor_frame: bool,
    /// The function's `foreach` iterators.
    iterator_items: Vec<Option<ForeachIterator>>,
    /// Where the caller wants the return value.
    return_slot: Option<u32>,
    /// The caller's line, for stack traces.
    call_line: u32,
    /// Which parameters were passed (for defaults).
    passed_parameter_items: Vec<bool>,
    /// The arguments as passed, for stack traces; named ones that a
    /// variadic parameter collected keep their name. An argument bound to
    /// a parameter is read from the parameter's slot (see
    /// [`CallFrame::read_trace_argument_items`]).
    trace_argument_items: Vec<TraceArgument>,
    /// `$this`.
    this_object: Option<ObjectHandle>,
    /// The class whose method this is (`self`, visibility checks).
    scope_class: Option<Rc<RuntimeClass>>,
    /// The class the method was called on (`static`).
    static_class: Option<Rc<RuntimeClass>>,
    /// The frame of a call run by [`ScriptRunner::run_nested_call`]: its
    /// return ends that nested run.
    is_call_boundary: bool,
    /// Whose `static $x` variables a method uses (see
    /// `RuntimeMethod::static_scope_id`); `u32::MAX` for a function.
    static_scope_id: u32,
    /// In a property hook: the property's name (`$this->name` is then the
    /// stored value).
    hook_property_name: Option<PhpString>,
    /// For a closure: its name (`{closure:/path/file.php:3}`).
    closure_label: Option<Rc<str>>,
    /// The exception the `catch` clauses being tried test.
    caught_exception: Option<ObjectHandle>,
    /// For each `try` region: what its `finally` block does when it ends.
    pending_action_items: Vec<Option<PendingAction>>,
    /// How many `@` expressions were running when the frame started: a
    /// `catch` here ends the ones started since.
    silence_base: usize,
    /// A generator resumed by one of its methods: stack traces show the
    /// generator called from `[internal function]`, then this method call.
    resume_trace_entry: Option<TraceEntry>,
}

/// An argument as a stack trace shows it.
#[derive(Clone)]
struct TraceArgument {
    argument_name: Option<Vec<u8>>,
    argument_value: PhpValue,
    /// For an argument bound to a parameter: the parameter's slot. Like
    /// PHP, traces and `func_get_args()` then show the parameter's value
    /// when they are made, and the frame keeps no copy of the argument (a
    /// copy would keep a second handle on an array passed by reference,
    /// and every write through the reference would copy the array).
    parameter_slot: Option<u32>,
    /// For a `#[\SensitiveParameter]`: traces show a
    /// `SensitiveParameterValue` holding the value instead.
    is_sensitive: bool,
}

impl TraceArgument {
    fn create_positional(argument_value: PhpValue) -> Self {
        Self {
            argument_name: None,
            argument_value: argument_value.resolve_reference(),
            parameter_slot: None,
            is_sensitive: false,
        }
    }

    /// An argument bound to the parameter in `variable_slot`.
    fn create_parameter(variable_slot: u32) -> Self {
        Self {
            argument_name: None,
            argument_value: PhpValue::Null,
            parameter_slot: Some(variable_slot),
            is_sensitive: false,
        }
    }
}

impl CallFrame {
    /// Calls `value_visitor` with the values a frame kept out of the
    /// engine's stack holds (a suspended generator's or fiber's): its
    /// variables, temporaries, `$this` and the exception it caught, for
    /// the cycle collector (php-src's `zend_unfinished_execution_gc()`).
    /// What it leaves out (foreach iterators, calls being prepared) only
    /// keeps more alive.
    fn visit_held_frame_values(
        &self,
        value_visitor: &mut dyn FnMut(nphp_runtime::php_object::HeldValue<'_>),
    ) {
        use nphp_runtime::php_object::HeldValue;
        for slot_value in self.variable_slot_items.iter().flatten() {
            value_visitor(HeldValue::Value(slot_value));
        }
        for temporary_value in &self.temporary_slot_items {
            value_visitor(HeldValue::Value(temporary_value));
        }
        if let Some(this_object) = &self.this_object {
            value_visitor(HeldValue::Object(this_object));
        }
        if let Some(caught_exception) = &self.caught_exception {
            value_visitor(HeldValue::Object(caught_exception));
        }
    }

    /// Starts preparing a call. Most frames prepare one call at a time, so
    /// the first one gets room for exactly one: a `Vec`'s default first
    /// room (four) would cost every frame of a deep recursion several
    /// hundred bytes, which count against `memory_limit`.
    fn push_pending_call(&mut self, pending_call: PendingCall) {
        if self.pending_call_items.capacity() == 0 {
            self.pending_call_items.reserve_exact(1);
        }
        self.pending_call_items.push(pending_call);
    }

    /// The arguments as stack traces show them now: an argument bound to a
    /// parameter has the parameter's current value (NULL once unset).
    fn read_trace_argument_items(&self) -> Vec<TraceArgument> {
        self.trace_argument_items
            .iter()
            .map(|trace_argument| match trace_argument.parameter_slot {
                Some(variable_slot) => TraceArgument {
                    argument_name: trace_argument.argument_name.clone(),
                    argument_value: self
                        .variable_slot_items
                        .get(variable_slot as usize)
                        .and_then(|slot_value| slot_value.as_ref())
                        .map(PhpValue::resolve_reference)
                        .unwrap_or_default(),
                    parameter_slot: None,
                    is_sensitive: trace_argument.is_sensitive,
                },
                None => trace_argument.clone(),
            })
            .collect()
    }

    /// The index in `variable_slot_items` of one of the running unit's
    /// variable slots.
    fn map_slot_index(&self, variable_slot: u32) -> usize {
        match &self.slot_translation {
            Some(slot_translation) => slot_translation[variable_slot as usize] as usize,
            None => variable_slot as usize,
        }
    }

    fn get_slot(&self, variable_slot: u32) -> &Option<PhpValue> {
        &self.variable_slot_items[self.map_slot_index(variable_slot)]
    }

    fn get_slot_mut(&mut self, variable_slot: u32) -> &mut Option<PhpValue> {
        let slot_index = self.map_slot_index(variable_slot);
        &mut self.variable_slot_items[slot_index]
    }

    /// The names of the variables, built from the function's slot names
    /// the first time.
    fn get_slot_name_items(&mut self) -> &mut Vec<Box<[u8]>> {
        if self.slot_name_items.is_none() {
            self.slot_name_items = Some(
                self.function_handle
                    .get_function()
                    .variable_name_items
                    .clone(),
            );
        }
        self.slot_name_items.as_mut().expect("just built")
    }

    /// The index of the variable named `variable_name`, added (unset) if
    /// the frame doesn't have it yet.
    fn find_or_add_variable(&mut self, variable_name: &[u8]) -> usize {
        let slot_name_items = self.get_slot_name_items();
        if let Some(slot_index) = slot_name_items
            .iter()
            .position(|slot_name| **slot_name == *variable_name)
        {
            return slot_index;
        }
        slot_name_items.push(variable_name.into());
        self.variable_slot_items.push(None);
        self.variable_slot_items.len() - 1
    }
}

/// The state of a running `foreach`.
enum ForeachIterator {
    /// Over an `Iterator` (or a generator): its methods give the values.
    Object {
        iterator_object: ObjectHandle,
        /// No value read yet (`next()` isn't called before the first).
        is_first: bool,
    },
    /// Over a snapshot of the array (copy-on-write makes it cheap).
    ByValue {
        array_value: PhpArray,
        next_position: usize,
    },
    /// Over the live array in a reference cell. While the loop runs, the
    /// array keeps element positions stable (see
    /// `PhpArray::begin_iteration`), so elements added during the loop
    /// are visited too.
    ByReference {
        container_cell: PhpReference,
        next_position: usize,
        /// The array being walked. If the variable now holds a different
        /// array, the loop continues on it from its internal pointer, as
        /// PHP's hash iterators do.
        storage_id: usize,
    },
    /// By reference over a plain object's properties: each property the
    /// loop reaches becomes a reference the loop variable is bound to.
    PropertyReference {
        object_handle: ObjectHandle,
        /// The names of the properties visible when the loop started.
        property_key_items: Vec<ArrayKey>,
        next_index: usize,
    },
}

/// The variable a path starts from; an unset variable starts as null.
fn get_root_value(current_frame: &mut CallFrame, variable_slot: u32) -> &mut PhpValue {
    current_frame
        .get_slot_mut(variable_slot)
        .get_or_insert(PhpValue::Null)
}

/// An exception being raised, with where it came from.
struct RaisedError {
    thrown_error: ThrownError,
    /// A fatal error that isn't an exception ("Cannot use [] for
    /// reading"): no "Uncaught", and nothing can catch it.
    is_fatal_error: bool,
    /// A built-in function's own line in the stack trace
    /// (`#0 /path(3): var_dump()`).
    builtin_trace_entry: Option<Box<TraceEntry>>,
    /// The script must stop this way (an error or `exit` inside a nested
    /// call, a fatal error with its own line).
    stop_reason: Option<Box<RunStop>>,
    /// The exception object, once there is one (`throw`, or an exception
    /// that left a nested call).
    thrown_object: Option<ObjectHandle>,
}

impl RaisedError {
    fn from_stop(run_stop: RunStop) -> Self {
        Self {
            thrown_error: ThrownError::create_error("Error", String::new()),
            is_fatal_error: false,
            builtin_trace_entry: None,
            stop_reason: Some(Box::new(run_stop)),
            thrown_object: None,
        }
    }

    fn from_object(thrown_object: ObjectHandle) -> Self {
        Self {
            thrown_error: ThrownError::create_error("Error", String::new()),
            is_fatal_error: false,
            builtin_trace_entry: None,
            stop_reason: None,
            thrown_object: Some(thrown_object),
        }
    }
}

impl From<ThrownError> for RaisedError {
    fn from(thrown_error: ThrownError) -> Self {
        Self {
            thrown_error,
            is_fatal_error: false,
            builtin_trace_entry: None,
            stop_reason: None,
            thrown_object: None,
        }
    }
}

/// What to do after an instruction.
enum InstructionFlow {
    Next,
    JumpTo(u32),
    /// Leave the current function with this value.
    Return(PhpValue),
    /// Start running a new frame (the current one continues after it).
    Enter(Box<CallFrame>),
    /// Enter a new frame and raise an error inside it at this line
    /// (missing arguments are reported from inside the callee).
    EnterAndRaise(Box<CallFrame>, RaisedError, u32),
    Stop(RunStop),
    /// Stop the generator at `yield` with this key and value.
    Yield(Option<PhpValue>, PhpValue),
    /// Stop the generator at `yield from` with this source.
    YieldFrom(PhpValue),
}

struct ScriptRunner<'run> {
    vm_setting: &'run VmSetting,
    /// The file tree `include` and the file functions use.
    file_access: Rc<dyn FileAccess>,
    /// The file of the code running now, for messages.
    active_unit_path: Rc<str>,
    standard_output: &'run mut dyn Write,
    /// Error handling, shutdown functions and output buffers.
    engine_state: engine_function::EngineState,
    /// `precision` and `serialize_precision`, which `ini_set()` changes.
    runtime_setting: nphp_runtime::value_conversion::RuntimeSetting,
    diagnostic_items: Vec<RuntimeDiagnostic>,
    /// Reflection is reading a class constant: a `#[\Deprecated]` one
    /// gives no deprecation.
    is_reflection_read: bool,
    /// The call stack; the running frame is taken out while it runs.
    /// Frames are boxed so that taking one out and putting it back (on
    /// every call and return) moves a pointer, not the whole frame.
    #[allow(clippy::vec_box)]
    frame_items: Vec<Box<CallFrame>>,
    /// Every compiled unit loaded in this request. They stay alive until
    /// the request ends: caches are keyed by a unit's address, which must
    /// not be reused by another unit.
    loaded_unit_items: Vec<Arc<CompiledScript>>,
    /// The addresses of `loaded_unit_items`, so a unit entered again (a
    /// cached file included in a loop) is kept once.
    loaded_unit_set: std::collections::HashSet<usize>,
    /// The last unit compiled for each included file and `eval` place,
    /// with its source: code that is included or eval'd again unchanged
    /// (Laravel's configuration files at every application boot, a Blade
    /// view rendered in a loop, a test runner booting the application for
    /// every test) runs the same unit, instead of a new one that would be
    /// kept until the request ends (memory growing in a long-running
    /// script; php-src frees its copies once they have run).
    reused_unit_map: std::collections::HashMap<Rc<str>, ReusableUnit>,
    /// Every file included so far (and the main script), for
    /// `include_once`.
    included_path_set: std::collections::HashSet<std::path::PathBuf>,
    /// The same paths in the order they were first included
    /// (`get_included_files()`).
    included_path_items: Vec<std::path::PathBuf>,
    /// Constants declared with `const`, by [`normalize_constant_name`].
    constant_map: FastHashMap<Vec<u8>, PhpValue>,
    /// Declared functions, by lowercase name.
    function_map: FastHashMap<Vec<u8>, FunctionHandle>,
    /// The slot of each global variable `global $x` found, by name (see
    /// [`ScriptRunner::find_global_cell`]).
    global_slot_map: FastHashMap<Vec<u8>, usize>,
    /// Each function's [`FunctionCache`], made at its first call.
    function_cache_map: FunctionCacheMap,
    /// `static $x` cells, by function, position and the class whose
    /// statics a method uses.
    static_cell_map: FastHashMap<(usize, u32, u32, u32), PhpReference>,
    /// Declared classes, by id.
    class_items: Vec<Rc<RuntimeClass>>,
    /// Class ids by lowercase name.
    class_map: FastHashMap<Vec<u8>, u32>,
    /// Each `class_alias()`: how many classes were declared before it,
    /// its lowercase name and its class (`get_declared_classes()`).
    class_alias_items: Vec<(usize, PhpString, u32)>,
    /// Class ids by exact name, for finding an object's class quickly.
    exact_class_map: FastHashMap<Vec<u8>, u32>,
    /// The magic methods running now, by object id, kind and property.
    magic_guard_set: HashSet<(u32, MagicGuardKind, Vec<u8>)>,
    /// Declared classes by the compiled class they came from.
    source_class_map: FastHashMap<(usize, u32), u32>,
    /// Anonymous classes declared so far (the `$n` in their names).
    anonymous_class_count: u32,
    /// Closures created so far (each has its own `static` variables).
    closure_count: u32,
    /// Objects whose `__clone` is running: their readonly properties
    /// may be set again.
    cloning_object_set: HashSet<u32>,
    /// Set while `$o->p++` writes its result: a typed property's error
    /// then says "Cannot increment property".
    property_step_word: Option<&'static str>,
    /// Set while a `Generator` method runs: the method call, for the stack
    /// traces of the generator's body.
    generator_resume_entry: Option<generator_operation::GeneratorMethodCall>,
    /// Empty lists kept for walking `yield from` chains, so that resuming
    /// a delegating generator doesn't allocate one each time.
    generator_chain_buffer_items: Vec<Vec<generator_operation::ChainLevel>>,
    /// `spl_autoload_register()` callbacks, in the order they run.
    autoloader_items: Vec<RegisteredAutoloader>,
    /// The classes being autoloaded now (lowercase names).
    autoloading_name_set: HashSet<Vec<u8>>,
    /// The fibers running now, innermost last.
    fiber_context_items: Vec<fiber_operation::FiberContext>,
    /// How many nested runs of the frame loop are going on.
    nested_run_depth: u32,
    /// The exception that unwinds a destroyed fiber; no `catch` takes it.
    graceful_exit_id: Option<u32>,
    /// The reference the last call of a function that returns by
    /// reference gave back (its value went to the caller's result slot).
    returned_reference: Option<ReturnedReference>,
    /// The stack trace entry of the built-in function making the next
    /// nested call (`call_user_func()` run as a function), which the
    /// callee's frame shows after its own.
    nested_resume_entry: Option<TraceEntry>,
    /// The built-in function whose warning or notice is being reported
    /// (`trigger_error()`): the error handler's stack trace shows it.
    error_source_entry: Option<TraceEntry>,
    /// The type `error_get_last()` gives the fatal error that stops the
    /// script (`E_COMPILE_ERROR` unless the frame loop says otherwise).
    fatal_error_type: i64,
    /// The loaded extensions and their data.
    extension_registry: native_extension::ExtensionRegistry,
    /// The line of the instruction running now.
    running_line: u32,
    /// `#[\Deprecated]` constants: their note, and whether an extension
    /// declared them (E_DEPRECATED, not E_USER_DEPRECATED).
    deprecated_constant_map: HashMap<Vec<u8>, (nphp_compiler::bytecode::DeprecationNote, bool)>,
    /// Where each global constant comes from, by normalized name
    /// (`ReflectionConstant`).
    constant_origin_map: HashMap<Vec<u8>, ConstantOrigin>,
    /// `$_ENV` and `$_REQUEST` until code first uses them.
    pending_superglobal_map: HashMap<Vec<u8>, PhpValue>,
    /// The INI settings of the engine and the extensions.
    ini_store: ini_directive::IniStore,
    /// Whether the main script returned `false` (a router script of the
    /// built-in web server declining a request).
    is_main_false: bool,
    /// The script stopped because it passed `memory_limit`: the frames
    /// it left are released once the error is shown.
    has_limit_error: bool,
    /// The buffers of finished frames, for the next calls.
    frame_pool: frame_pool::FramePool,
}

/// A callable `spl_autoload_register()` took, with the class scope it was
/// registered in: PHP resolves the callable there once (its
/// `zend_fcall_info_cache`), so `[$this, 'protectedMethod']` registered
/// from another class always goes through `__call`, wherever the
/// autoloader later runs.
#[derive(Clone)]
struct RegisteredAutoloader {
    callable_value: PhpValue,
    scope_class: Option<Rc<RuntimeClass>>,
}

impl ScriptRunner<'_> {
    fn run_frame_stack(&mut self) -> RunStop {
        'frame_loop: loop {
            if has_pending_release_items()
                && let Some(run_stop) = self.run_pending_destructors()
            {
                return run_stop;
            }
            let mut current_frame = self.frame_items.pop().expect("a frame is running");
            let function_handle = current_frame.function_handle.clone();
            let compiled_function = function_handle.get_function();
            let has_slot_translation = current_frame.slot_translation.is_some();
            loop {
                // Most instructions the slow path runs (calls, properties,
                // paths) are never fast: the fast loop isn't entered for
                // them.
                if !has_slot_translation
                    && compiled_function
                        .instruction_items
                        .get(current_frame.instruction_index)
                        .is_some_and(may_run_fast)
                {
                    run_fast_instruction_items(
                        &mut current_frame,
                        &compiled_function.instruction_items,
                    );
                }
                let instruction_index = current_frame.instruction_index;
                let current_instruction = &compiled_function.instruction_items[instruction_index];
                // A built-in function's messages point at the line that called
                // it.
                let message_path = if compiled_function.is_internal {
                    &current_frame.call_path
                } else {
                    &function_handle.unit_path
                };
                if !Rc::ptr_eq(&self.active_unit_path, message_path) {
                    self.active_unit_path = message_path.clone();
                }
                let line_number = if compiled_function.is_internal {
                    current_frame.call_line
                } else {
                    compiled_function.line_number_items[instruction_index]
                };
                self.running_line = line_number;
                let step_result = self.run_instruction(
                    compiled_function,
                    &mut current_frame,
                    current_instruction,
                    line_number,
                );
                // A warning's error handler may throw: the exception then
                // comes from this instruction.
                let step_result = if self.diagnostic_items.is_empty() {
                    step_result
                } else {
                    match self.flush_diagnostic_items(line_number, Some(&mut current_frame)) {
                        Ok(()) => step_result,
                        Err(raised_error) => match step_result {
                            Ok(InstructionFlow::Stop(run_stop)) => {
                                Ok(InstructionFlow::Stop(run_stop))
                            }
                            _ => Err(raised_error),
                        },
                    }
                };
                // A write filled a chunked output buffer: its callback runs
                // now, as php-src runs it inside the write.
                let step_result = if self.engine_state.has_full_chunk {
                    match self.flush_full_chunks(Some(&mut current_frame), line_number) {
                        Ok(()) => step_result,
                        Err(raised_error) => match step_result {
                            Ok(InstructionFlow::Stop(run_stop)) => {
                                Ok(InstructionFlow::Stop(run_stop))
                            }
                            _ => Err(raised_error),
                        },
                    }
                } else {
                    step_result
                };
                // An allocation passed `memory_limit` while the instruction
                // ran: PHP's fatal error stops the script now (php-src's
                // VM interrupt for a delayed OOM).
                // A server's monitor asked for the trace of this slow
                // request: it is written now, and the script goes on.
                if nphp_runtime::allocation_counter::has_pending_interrupt()
                    && nphp_runtime::allocation_counter::take_trace_request()
                {
                    crate::slow_trace::deliver_trace(
                        &self.collect_slow_trace_frames(&current_frame),
                    );
                }
                if nphp_runtime::allocation_counter::has_pending_interrupt() {
                    // php-fpm's `request_terminate_timeout`: the request
                    // ends here, with nothing more run.
                    if nphp_runtime::allocation_counter::is_request_terminated() {
                        std::panic::resume_unwind(Box::new(crate::slow_trace::RequestTermination));
                    }
                    drop(step_result);
                    if nphp_runtime::allocation_counter::take_execution_timeout() {
                        return self.stop_at_timeout(current_frame, line_number);
                    }
                    return self.stop_at_limit_error(current_frame, line_number);
                }
                match step_result {
                    Ok(InstructionFlow::Next) => {
                        release_read_temporaries(&mut current_frame, instruction_index);
                        current_frame.instruction_index += 1;
                        if has_pending_release_items() {
                            self.frame_items.push(current_frame);
                            continue 'frame_loop;
                        }
                    }
                    Ok(InstructionFlow::JumpTo(target_index)) => {
                        release_read_temporaries(&mut current_frame, instruction_index);
                        current_frame.instruction_index = target_index as usize;
                        if has_pending_release_items() {
                            self.frame_items.push(current_frame);
                            continue 'frame_loop;
                        }
                    }
                    Ok(InstructionFlow::Return(return_value)) => {
                        // A reference (`function &f()`) is handed back as its
                        // value; `$a = &f()` and `offsetGet()` writes find the
                        // reference here.
                        let return_value = match return_value {
                            PhpValue::Reference(reference_cell) => {
                                let plain_value = reference_cell.get_value();
                                self.returned_reference = Some(ReturnedReference {
                                    frame_depth: self.frame_items.len(),
                                    return_slot: if current_frame.is_call_boundary {
                                        None
                                    } else {
                                        current_frame.return_slot
                                    },
                                    reference_cell,
                                });
                                plain_value
                            }
                            plain_value => {
                                self.returned_reference = None;
                                plain_value
                            }
                        };
                        if compiled_function.is_internal {
                            release_argument_copies(&mut current_frame);
                        }
                        if current_frame.is_call_boundary {
                            self.frame_pool.recycle_frame(current_frame);
                            return RunStop::BoundaryReturned(return_value);
                        }
                        let return_slot = current_frame.return_slot;
                        if current_frame.is_constructor_frame
                            && let Some(caller_frame) = self.frame_items.last_mut()
                        {
                            caller_frame.constructing_slot_items.pop();
                        }
                        let Some(caller_frame) = self.frame_items.last_mut() else {
                            // The script's globals stay for the shutdown
                            // destructors.
                            self.frame_items.push(current_frame);
                            self.is_main_false = matches!(return_value, PhpValue::Bool(false));
                            return RunStop::Returned;
                        };
                        // An included file hands the includer's variables back.
                        if current_frame.slot_translation.is_some() {
                            caller_frame.variable_slot_items =
                                std::mem::take(&mut current_frame.variable_slot_items);
                            caller_frame.slot_name_items = current_frame.slot_name_items.take();
                        }
                        self.frame_pool.recycle_frame(current_frame);
                        let Some(caller_frame) = self.frame_items.last_mut() else {
                            return RunStop::Returned;
                        };
                        if let Some(return_slot) = return_slot {
                            caller_frame.temporary_slot_items[return_slot as usize] = return_value;
                        }
                        continue 'frame_loop;
                    }
                    Ok(InstructionFlow::Enter(callee_frame)) => {
                        current_frame.instruction_index += 1;
                        self.frame_items.push(current_frame);
                        self.frame_items.push(callee_frame);
                        continue 'frame_loop;
                    }
                    Ok(InstructionFlow::EnterAndRaise(callee_frame, raised_error, error_line)) => {
                        // The error is raised inside the callee (its trace
                        // shows the call), and nothing there can catch it.
                        current_frame.instruction_index += 1;
                        self.frame_items.push(current_frame);
                        let thrown_object = self.create_error_object(
                            &raised_error.thrown_error,
                            raised_error
                                .builtin_trace_entry
                                .map(|trace_entry| *trace_entry),
                            &callee_frame,
                            error_line,
                        );
                        if let Some(run_stop) =
                            self.unwind_exception(callee_frame, thrown_object, usize::MAX)
                        {
                            return run_stop;
                        }
                        continue 'frame_loop;
                    }
                    Ok(InstructionFlow::Yield(yielded_key, yielded_value)) => {
                        // A generator's frame is always a nested call's.
                        current_frame.instruction_index += 1;
                        return RunStop::BoundaryYielded(current_frame, yielded_key, yielded_value);
                    }
                    Ok(InstructionFlow::YieldFrom(source_value)) => {
                        current_frame.instruction_index += 1;
                        return RunStop::BoundaryDelegated(current_frame, source_value);
                    }
                    Ok(InstructionFlow::Stop(run_stop)) => {
                        if matches!(run_stop, RunStop::Exited(_)) {
                            self.frame_items.push(current_frame);
                        }
                        return run_stop;
                    }
                    Err(raised_error) if raised_error.stop_reason.is_some() => {
                        let run_stop = *raised_error.stop_reason.expect("checked by the guard");
                        match run_stop {
                            RunStop::Exited(_) => self.frame_items.push(current_frame),
                            RunStop::FiberSuspended(_) => {
                                // It resumes after the `Fiber::suspend()` call.
                                current_frame.instruction_index += 1;
                                self.frame_items.push(current_frame);
                            }
                            _ => {}
                        }
                        return run_stop;
                    }
                    Err(raised_error) if raised_error.is_fatal_error => {
                        self.fatal_error_type = engine_function::E_ERROR;
                        let trace_text = self.format_trace_text(None, &current_frame);
                        return RunStop::Fatal(
                            raised_error.thrown_error.error_message,
                            line_number,
                            trace_text,
                            current_frame.function_handle.unit_path.clone(),
                        );
                    }
                    Err(raised_error) => {
                        let thrown_object = match raised_error.thrown_object {
                            Some(thrown_object) => thrown_object,
                            None => self.create_error_object(
                                &raised_error.thrown_error,
                                raised_error
                                    .builtin_trace_entry
                                    .map(|trace_entry| *trace_entry),
                                &current_frame,
                                line_number,
                            ),
                        };
                        // Objects the failed instruction released are destroyed
                        // before the exception moves on (php-src chains a
                        // destructor's exception to it).
                        let thrown_object =
                            self.destroy_released_objects(&mut current_frame, thrown_object);
                        if let Some(run_stop) =
                            self.unwind_exception(current_frame, thrown_object, instruction_index)
                        {
                            return run_stop;
                        }
                        continue 'frame_loop;
                    }
                }
            }
        }
    }

    fn run_instruction(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        instruction: &Instruction,
        line_number: u32,
    ) -> Result<InstructionFlow, RaisedError> {
        let runtime_setting = self.runtime_setting;
        match instruction {
            Instruction::Echo { value_operand } => {
                let php_value = self.take_operand(compiled_function, current_frame, *value_operand);
                let string_value =
                    self.convert_value_to_text(current_frame, &php_value, line_number)?;
                // Warnings raised while converting come before the text.
                self.flush_diagnostic_items(line_number, Some(current_frame))?;
                if !self.write_output_bytes(string_value.get_byte_slice()) {
                    return Ok(InstructionFlow::Stop(RunStop::OutputClosed));
                }
            }
            Instruction::Print {
                value_operand,
                result_slot,
            } => {
                let php_value = self.take_operand(compiled_function, current_frame, *value_operand);
                let string_value =
                    self.convert_value_to_text(current_frame, &php_value, line_number)?;
                self.flush_diagnostic_items(line_number, Some(current_frame))?;
                if !self.write_output_bytes(string_value.get_byte_slice()) {
                    return Ok(InstructionFlow::Stop(RunStop::OutputClosed));
                }
                current_frame.temporary_slot_items[*result_slot as usize] = PhpValue::Int(1);
            }
            Instruction::Assign {
                variable_slot,
                value_operand,
                result_slot,
            } => {
                let php_value = self.take_operand(compiled_function, current_frame, *value_operand);
                if let Some(result_slot) = result_slot {
                    current_frame.temporary_slot_items[*result_slot as usize] = php_value.clone();
                }
                assign_variable_slot(current_frame, *variable_slot, php_value);
            }
            Instruction::CompoundAssign {
                binary_operator,
                variable_slot,
                value_operand,
                result_slot,
            } => {
                let is_undefined = current_frame.get_slot(*variable_slot).is_none();
                let current_value = self.read_operand(
                    compiled_function,
                    current_frame,
                    Operand::Variable(*variable_slot),
                );
                // "Undefined variable" is raised before the result is
                // stored, as in PHP: an error handler that unsets the
                // variable doesn't undo the assignment.
                if is_undefined {
                    self.flush_diagnostic_items(line_number, Some(current_frame))?;
                }
                let mut right_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                let mut current_value = current_value;
                if *binary_operator == BinaryOperator::Concat {
                    current_value =
                        self.prepare_text_operand(current_frame, current_value, line_number)?;
                    right_value =
                        self.prepare_text_operand(current_frame, right_value, line_number)?;
                    // `$text .= $more` on a string appends in place, as
                    // php-src does when the string isn't shared: the copy
                    // read above is dropped first, so the variable holds
                    // the only one.
                    // (Only when the variable holds a string itself: an
                    // object converted by `__toString()` is replaced.)
                    let is_string_slot = match current_frame.get_slot(*variable_slot) {
                        Some(PhpValue::String(_)) => true,
                        Some(PhpValue::Reference(php_reference)) => {
                            php_reference.update_value(|referenced_value| {
                                matches!(referenced_value, PhpValue::String(_))
                            })
                        }
                        _ => false,
                    };
                    if is_string_slot
                        && let (PhpValue::String(_), PhpValue::String(right_text)) =
                            (&current_value, &right_value)
                    {
                        drop(current_value);
                        let appended_value = current_frame
                            .get_slot_mut(*variable_slot)
                            .as_mut()
                            .and_then(|slot_value| {
                                append_text_in_place(slot_value, right_text, result_slot.is_some())
                            });
                        if let Some(appended_value) = appended_value {
                            if let Some(result_slot) = result_slot {
                                current_frame.temporary_slot_items[*result_slot as usize] =
                                    appended_value;
                            }
                            return Ok(InstructionFlow::Next);
                        }
                        current_value = self.read_operand(
                            compiled_function,
                            current_frame,
                            Operand::Variable(*variable_slot),
                        );
                    }
                }
                let new_value = compute_binary_operation(
                    *binary_operator,
                    &current_value,
                    &right_value,
                    &runtime_setting,
                    &mut self.diagnostic_items,
                )?;
                if let Some(result_slot) = result_slot {
                    current_frame.temporary_slot_items[*result_slot as usize] = new_value.clone();
                }
                assign_variable_slot(current_frame, *variable_slot, new_value);
            }
            Instruction::CoalesceAssignJump {
                variable_slot,
                result_slot,
                end_index,
            } => {
                let current_value = read_variable_quietly(current_frame, *variable_slot);
                if !matches!(current_value, PhpValue::Null) {
                    if let Some(result_slot) = result_slot {
                        current_frame.temporary_slot_items[*result_slot as usize] = current_value;
                    }
                    return Ok(InstructionFlow::JumpTo(*end_index));
                }
            }
            Instruction::StepVariable {
                step_kind,
                variable_slot,
                result_slot,
            } => {
                let current_value = self.read_operand(
                    compiled_function,
                    current_frame,
                    Operand::Variable(*variable_slot),
                );
                let new_value = step_value(*step_kind, &current_value, &mut self.diagnostic_items)?;
                if let Some(result_slot) = result_slot {
                    let is_prefix =
                        matches!(step_kind, StepKind::PreIncrement | StepKind::PreDecrement);
                    current_frame.temporary_slot_items[*result_slot as usize] = if is_prefix {
                        new_value.clone()
                    } else {
                        current_value
                    };
                }
                assign_variable_slot(current_frame, *variable_slot, new_value);
            }
            Instruction::Binary {
                binary_operator,
                left_operand,
                right_operand,
                result_slot,
            } => {
                let mut left_value =
                    self.read_operand(compiled_function, current_frame, *left_operand);
                let mut right_value =
                    self.read_operand(compiled_function, current_frame, *right_operand);
                if *binary_operator == BinaryOperator::Concat {
                    left_value =
                        self.prepare_text_operand(current_frame, left_value, line_number)?;
                    right_value =
                        self.prepare_text_operand(current_frame, right_value, line_number)?;
                } else if matches!(
                    binary_operator,
                    BinaryOperator::Equal
                        | BinaryOperator::NotEqual
                        | BinaryOperator::Less
                        | BinaryOperator::LessEqual
                        | BinaryOperator::Spaceship
                ) {
                    // Lazy objects are compared once initialized (with a
                    // string, `__toString()` needs no initialization).
                    if matches!(
                        (&left_value, &right_value),
                        (PhpValue::Object(_), PhpValue::Object(_))
                    ) {
                        left_value = self.initialize_lazy_value(current_frame, left_value)?;
                        right_value = self.initialize_lazy_value(current_frame, right_value)?;
                    }
                    // An object with `__toString` compares with a string as
                    // its string.
                    if matches!(right_value, PhpValue::String(_)) {
                        left_value =
                            self.prepare_comparable_object(current_frame, left_value, line_number)?;
                    } else if matches!(left_value, PhpValue::String(_)) {
                        right_value = self.prepare_comparable_object(
                            current_frame,
                            right_value,
                            line_number,
                        )?;
                    }
                }
                // Arrays and objects may hold objects to compare with
                // strings, which needs `__toString()`.
                let compare_result = if matches!(
                    binary_operator,
                    BinaryOperator::Equal
                        | BinaryOperator::NotEqual
                        | BinaryOperator::Less
                        | BinaryOperator::LessEqual
                        | BinaryOperator::Spaceship
                ) && matches!(
                    (
                        left_value.resolve_reference(),
                        right_value.resolve_reference()
                    ),
                    (PhpValue::Array(_), PhpValue::Array(_))
                        | (PhpValue::Object(_), PhpValue::Object(_))
                ) {
                    Some(self.compare_nested_values(
                        current_frame,
                        &left_value,
                        &right_value,
                        line_number,
                    )?)
                } else {
                    None
                };
                let result_value = match compare_result {
                    Some(compare_result) => match binary_operator {
                        BinaryOperator::Equal => PhpValue::Bool(compare_result == 0),
                        BinaryOperator::NotEqual => PhpValue::Bool(compare_result != 0),
                        BinaryOperator::Less => PhpValue::Bool(compare_result < 0),
                        BinaryOperator::LessEqual => PhpValue::Bool(compare_result <= 0),
                        _ => PhpValue::Int(i64::from(compare_result)),
                    },
                    None => compute_binary_operation(
                        *binary_operator,
                        &left_value,
                        &right_value,
                        &runtime_setting,
                        &mut self.diagnostic_items,
                    )?,
                };
                current_frame.temporary_slot_items[*result_slot as usize] = result_value;
            }
            Instruction::Unary {
                unary_operator,
                value_operand,
                result_slot,
            } => {
                let php_value = self.read_operand(compiled_function, current_frame, *value_operand);
                let result_value = compute_unary_operation(
                    *unary_operator,
                    &php_value,
                    &runtime_setting,
                    &mut self.diagnostic_items,
                )?;
                current_frame.temporary_slot_items[*result_slot as usize] = result_value;
            }
            Instruction::Cast {
                cast_target,
                value_operand,
                result_slot,
            } => {
                let php_value = self.take_operand(compiled_function, current_frame, *value_operand);
                let result_value = match cast_target {
                    CastTarget::Bool => {
                        PhpValue::Bool(convert_to_bool(&php_value, &mut self.diagnostic_items))
                    }
                    CastTarget::Int => {
                        PhpValue::Int(convert_to_int(&php_value, &mut self.diagnostic_items))
                    }
                    CastTarget::Float => {
                        PhpValue::Float(convert_to_float(&php_value, &mut self.diagnostic_items))
                    }
                    CastTarget::String => PhpValue::String(self.convert_value_to_text(
                        current_frame,
                        &php_value,
                        line_number,
                    )?),
                    CastTarget::Array => {
                        // A lazy object isn't initialized: its lazy
                        // properties are left out; an initialized proxy
                        // gives its instance's.
                        let php_value = match php_value {
                            PhpValue::Object(object_handle) if object_handle.is_lazy() => {
                                PhpValue::Object(ScriptRunner::find_proxy_target(&object_handle))
                            }
                            other_value => other_value,
                        };
                        // A class's own `get_properties` (SimpleXML).
                        let handler_table = match &php_value {
                            PhpValue::Object(object_handle) => self.collect_handler_properties(
                                Some(&mut *current_frame),
                                object_handle,
                            )?,
                            _ => None,
                        };
                        match handler_table {
                            Some(property_table) => PhpValue::Array(convert_value_to_array(
                                &PhpValue::Array(property_table),
                            )),
                            None => PhpValue::Array(convert_value_to_array(&php_value)),
                        }
                    }
                    CastTarget::Object => PhpValue::Object(convert_value_to_object(&php_value)),
                };
                current_frame.temporary_slot_items[*result_slot as usize] = result_value;
            }
            Instruction::Copy {
                value_operand,
                result_slot,
            } => {
                let php_value = self.read_operand(compiled_function, current_frame, *value_operand);
                current_frame.temporary_slot_items[*result_slot as usize] = php_value;
            }
            Instruction::ToBool {
                value_operand,
                result_slot,
            } => {
                let php_value = self.read_operand(compiled_function, current_frame, *value_operand);
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Bool(convert_to_bool(&php_value, &mut self.diagnostic_items));
            }
            Instruction::Jump { target_index } => {
                return Ok(InstructionFlow::JumpTo(*target_index));
            }
            Instruction::JumpIfFalse {
                condition_operand,
                target_index,
            } => {
                let php_value =
                    self.read_operand(compiled_function, current_frame, *condition_operand);
                if !convert_to_bool(&php_value, &mut self.diagnostic_items) {
                    return Ok(InstructionFlow::JumpTo(*target_index));
                }
            }
            Instruction::JumpIfTrue {
                condition_operand,
                target_index,
            } => {
                let php_value =
                    self.read_operand(compiled_function, current_frame, *condition_operand);
                if convert_to_bool(&php_value, &mut self.diagnostic_items) {
                    return Ok(InstructionFlow::JumpTo(*target_index));
                }
            }
            Instruction::CoalesceJump {
                value_operand,
                result_slot,
                end_index,
            } => {
                let php_value = read_operand_quietly(current_frame, *value_operand);
                if !matches!(php_value, PhpValue::Null) {
                    current_frame.temporary_slot_items[*result_slot as usize] = php_value;
                    return Ok(InstructionFlow::JumpTo(*end_index));
                }
            }
            Instruction::IssetVariable {
                variable_slot,
                result_slot,
            } => {
                let is_set = !matches!(
                    read_variable_quietly(current_frame, *variable_slot),
                    PhpValue::Null
                );
                current_frame.temporary_slot_items[*result_slot as usize] = PhpValue::Bool(is_set);
            }
            Instruction::EmptyVariable {
                variable_slot,
                result_slot,
            } => {
                let php_value = read_variable_quietly(current_frame, *variable_slot);
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Bool(!convert_to_bool(&php_value, &mut self.diagnostic_items));
            }
            Instruction::EmptyValue {
                value_operand,
                result_slot,
            } => {
                let php_value = self.read_operand(compiled_function, current_frame, *value_operand);
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Bool(!convert_to_bool(&php_value, &mut self.diagnostic_items));
            }
            Instruction::UnsetVariable { variable_slot } => {
                // Unsetting a reference only unbinds this name.
                let old_value = current_frame.get_slot_mut(*variable_slot).take();
                drop(old_value);
            }
            Instruction::FetchConstant {
                name_index,
                fallback_index,
                result_slot,
            } => {
                let constant_name = read_constant_name(compiled_function, *name_index);
                let constant_value = self.find_constant(constant_name).or_else(|| {
                    fallback_index.and_then(|fallback_index| {
                        self.find_constant(read_constant_name(compiled_function, fallback_index))
                    })
                });
                let Some(constant_value) = constant_value else {
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Undefined constant \"{}\"",
                            String::from_utf8_lossy(constant_name)
                        ),
                    )
                    .into());
                };
                if !self.deprecated_constant_map.is_empty() {
                    self.report_constant_deprecation(
                        compiled_function,
                        *name_index,
                        *fallback_index,
                    );
                }
                current_frame.temporary_slot_items[*result_slot as usize] = constant_value;
            }
            Instruction::DeprecateConstant {
                name_index,
                deprecation_note,
            } => {
                let constant_name = read_constant_name(compiled_function, *name_index);
                self.deprecated_constant_map.insert(
                    normalize_constant_name(constant_name),
                    (deprecation_note.clone(), compiled_function.is_internal),
                );
            }
            Instruction::DeclareConstant {
                name_index,
                value_operand,
            } => {
                let constant_name = read_constant_name(compiled_function, *name_index);
                let mut constant_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                let mut existing_value = self.find_constant(constant_name);
                // An extension's stub keeps a constant the engine or the
                // extension's own code has set; one the engine knows
                // without a declaration (`E_ERROR`) is declared here with
                // the engine's value, for `get_defined_constants()`.
                if compiled_function.is_internal
                    && !self
                        .constant_map
                        .contains_key(&normalize_constant_name(constant_name))
                    && let Some(engine_value) = existing_value.take()
                {
                    constant_value = engine_value;
                }
                if existing_value.is_some() {
                    if compiled_function.is_internal {
                        return Ok(InstructionFlow::Next);
                    }
                    self.diagnostic_items
                        .push(RuntimeDiagnostic::create_warning(format!(
                            "Constant {} already defined, this will be an error in PHP 9",
                            String::from_utf8_lossy(constant_name)
                        )));
                } else {
                    let normalized_name = normalize_constant_name(constant_name);
                    let attribute_source = compiled_function
                        .constant_attribute_items
                        .iter()
                        .find(|(attribute_owner, _)| &attribute_owner[..] == constant_name)
                        .map(|(_, attribute_items)| {
                            (
                                current_frame.function_handle.create_sibling(None),
                                attribute_items.clone(),
                            )
                        });
                    let constant_origin = if compiled_function.is_internal {
                        ConstantOrigin {
                            declared_name: PhpString::from(constant_name),
                            declaration_index: self.constant_origin_map.len(),
                            file_path: None,
                            extension_name: self
                                .extension_registry
                                .stub_module_map
                                .get(
                                    &(Arc::as_ptr(&current_frame.function_handle.compiled_script)
                                        as usize),
                                )
                                .map(|extension_module| extension_module.extension_name),
                            attribute_source,
                        }
                    } else {
                        ConstantOrigin {
                            declared_name: PhpString::from(constant_name),
                            declaration_index: self.constant_origin_map.len(),
                            file_path: Some(current_frame.function_handle.unit_path.clone()),
                            extension_name: None,
                            attribute_source,
                        }
                    };
                    self.constant_origin_map
                        .insert(normalized_name.clone(), constant_origin);
                    self.constant_map.insert(normalized_name, constant_value);
                }
            }
            Instruction::DeclareFunction { function_index } => {
                let function_handle = current_frame
                    .function_handle
                    .create_sibling(Some(*function_index));
                let function_name = function_handle.get_function().function_name.clone();
                let lower_name = function_name.to_ascii_lowercase();
                if let Some(existing_handle) = self.function_map.get(&lower_name) {
                    let error_message = format!(
                        "Cannot redeclare function {}() (previously declared in {}:{})",
                        String::from_utf8_lossy(&function_name),
                        existing_handle.unit_path,
                        existing_handle.get_function().declared_line
                    );
                    let trace_text = self.format_trace_text(None, current_frame);
                    return Ok(InstructionFlow::Stop(RunStop::Fatal(
                        error_message,
                        line_number,
                        trace_text,
                        current_frame.function_handle.unit_path.clone(),
                    )));
                }
                self.function_map.insert(lower_name, function_handle);
            }
            Instruction::InitCall {
                name_index,
                fallback_index,
            } => {
                let instruction_index = current_frame.instruction_index;
                // A call site keeps the function it found (php-src caches it
                // in the run-time cache): functions are never removed, so
                // the name finds the same one every time.
                let cached_target = current_frame
                    .function_cache
                    .call_target_items
                    .borrow()
                    .get(instruction_index)
                    .and_then(Clone::clone);
                let function_name = read_constant_name(compiled_function, *name_index);
                let call_target = cached_target.or_else(|| {
                    let found_target = self.find_call_target(function_name).or_else(|| {
                        fallback_index.and_then(|fallback_index| {
                            self.find_call_target(read_constant_name(
                                compiled_function,
                                fallback_index,
                            ))
                        })
                    })?;
                    let mut call_target_items =
                        current_frame.function_cache.call_target_items.borrow_mut();
                    if call_target_items.is_empty() {
                        let old_capacity = call_target_items.capacity();
                        call_target_items.resize(compiled_function.instruction_items.len(), None);
                        hide_engine_cache(&call_target_items, old_capacity);
                    }
                    if let Some(target_entry) = call_target_items.get_mut(instruction_index) {
                        *target_entry = Some(found_target.clone());
                    }
                    Some(found_target)
                });
                let Some(call_target) = call_target else {
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Call to undefined function {}()",
                            String::from_utf8_lossy(function_name)
                        ),
                    )
                    .into());
                };
                current_frame.push_pending_call(PendingCall {
                    call_target,
                    display_name: match &current_frame.function_cache.constant_value_items
                        [*name_index as usize]
                    {
                        PhpValue::String(name_string) => name_string.clone(),
                        _ => PhpString::from(function_name),
                    },
                    positional_items: self.frame_pool.take_argument_items(),
                    named_items: Vec::new(),
                    method_context: None,
                    magic_name: None,
                    captured_items: Vec::new(),
                    function_label: None,
                });
            }
            Instruction::SendValue {
                value_operand,
                value_source,
                name_index,
            } => {
                let php_value = self.take_operand(compiled_function, current_frame, *value_operand);
                let parameter_info =
                    self.find_send_parameter(compiled_function, current_frame, *name_index);
                if let Some((parameter_position, parameter_info)) = parameter_info
                    && parameter_info.is_by_reference
                    && !parameter_info.is_prefer_reference
                {
                    match value_source {
                        ValueSource::CallResult => self.diagnostic_items.push(RuntimeDiagnostic {
                            diagnostic_level: DiagnosticLevel::Notice,
                            diagnostic_message: "Only variables should be passed by reference"
                                .to_string(),
                        }),
                        ValueSource::ThisObject => {}
                        ValueSource::Expression => {
                            let pending_call = current_frame
                                .pending_call_items
                                .last()
                                .expect("a call is pending");
                            let parameter_label = if parameter_info.is_variadic {
                                String::new()
                            } else {
                                format!(
                                    " (${})",
                                    String::from_utf8_lossy(&parameter_info.parameter_name)
                                )
                            };
                            return Err(ThrownError::create_error(
                                "Error",
                                format!(
                                    "{}(): Argument #{}{parameter_label} could not be passed by reference",
                                    self.get_target_name(pending_call),
                                    parameter_position + 1,
                                ),
                            )
                            .into());
                        }
                    }
                }
                self.push_argument_value(compiled_function, current_frame, *name_index, php_value)?;
            }
            Instruction::SendVariable {
                variable_slot,
                name_index,
            } => {
                let is_by_reference = self
                    .find_send_parameter(compiled_function, current_frame, *name_index)
                    .is_some_and(|(_, parameter_info)| parameter_info.is_by_reference);
                let php_value = if is_by_reference {
                    PhpValue::Reference(make_slot_reference(current_frame, *variable_slot))
                } else {
                    self.read_operand(
                        compiled_function,
                        current_frame,
                        Operand::Variable(*variable_slot),
                    )
                };
                self.push_argument_value(compiled_function, current_frame, *name_index, php_value)?;
            }
            Instruction::SendSpread {
                value_operand,
                source_slot,
            } => {
                let spread_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                if let PhpValue::Object(object_handle) = &spread_value
                    && self.is_traversable_object(object_handle)
                {
                    self.walk_traversable(
                        current_frame,
                        object_handle.clone(),
                        line_number,
                        &mut |script_runner, current_frame, key_value, element_value| {
                            script_runner.send_traversable_argument(
                                compiled_function,
                                current_frame,
                                key_value,
                                element_value,
                                line_number,
                            )
                        },
                    )?;
                    return Ok(InstructionFlow::Next);
                }
                let PhpValue::Array(spread_array) = spread_value else {
                    return Err(ThrownError::create_error(
                        "TypeError",
                        format!(
                            "Only arrays and Traversables can be unpacked, {} given",
                            spread_value.get_type_name()
                        ),
                    )
                    .into());
                };
                for (array_key, element_value) in spread_array.iterate_entry_items() {
                    match array_key {
                        ArrayKey::Int(int_key) => {
                            if !current_frame
                                .pending_call_items
                                .last()
                                .expect("a call is pending")
                                .named_items
                                .is_empty()
                            {
                                return Err(ThrownError::create_error(
                                    "Error",
                                    "Cannot use positional argument after named argument during unpacking",
                                )
                                .into());
                            }
                            // An element going to a `&$p` parameter is passed
                            // by reference when the array is a variable.
                            let is_by_reference = source_slot.is_some()
                                && self
                                    .find_send_parameter(compiled_function, current_frame, None)
                                    .is_some_and(|(_, parameter_info)| {
                                        parameter_info.is_by_reference
                                    });
                            let argument_value = match source_slot {
                                Some(source_slot) if is_by_reference => {
                                    let path_key_items = vec![PathKey::Key(PhpValue::Int(int_key))];
                                    PhpValue::Reference(self.apply_path_action(
                                        current_frame,
                                        ResolvedRoot::Variable(*source_slot),
                                        &path_key_items,
                                        true,
                                        ObjectPathMode::Indirect,
                                        line_number,
                                        &mut take_element_reference,
                                    )?)
                                }
                                _ => element_value.resolve_reference(),
                            };
                            current_frame
                                .pending_call_items
                                .last_mut()
                                .expect("a call is pending")
                                .positional_items
                                .push(argument_value);
                        }
                        ArrayKey::String(string_key) => {
                            current_frame
                                .pending_call_items
                                .last_mut()
                                .expect("a call is pending")
                                .named_items
                                .push((
                                    string_key.get_byte_slice().into(),
                                    element_value.resolve_reference(),
                                ));
                        }
                    }
                }
            }
            Instruction::DoCall { result_slot } => {
                let mut pending_call = current_frame
                    .pending_call_items
                    .pop()
                    .expect("a call is pending");
                self.flush_diagnostic_items(line_number, Some(current_frame))?;
                match pending_call.call_target {
                    CallTarget::Builtin(
                        BuiltinFunction::ClosureCall | BuiltinFunction::ClosureInvoke,
                    ) => {
                        pending_call = self.redirect_closure_call(pending_call)?;
                    }
                    CallTarget::Builtin(BuiltinFunction::ClosureFromCallable) => {
                        let callable_value = pending_call
                            .positional_items
                            .first()
                            .map(PhpValue::resolve_reference)
                            .unwrap_or_default();
                        let closure_value = match &callable_value {
                            PhpValue::Object(object_handle)
                                if closure_operation::read_closure_data(object_handle)
                                    .is_some() =>
                            {
                                callable_value.clone()
                            }
                            _ => match self
                                .autoload_callable_class(Some(&mut *current_frame), &callable_value)
                                .and_then(|()| {
                                    self.resolve_callable(current_frame, &callable_value)
                                }) {
                                Ok(callable_call) => self.make_callable_closure(callable_call),
                                Err(raised_error) => {
                                    return Err(self.make_from_callable_error(
                                        raised_error,
                                        &callable_value,
                                        line_number,
                                    ));
                                }
                            },
                        };
                        if let Some(result_slot) = result_slot {
                            current_frame.temporary_slot_items[*result_slot as usize] =
                                closure_value;
                        }
                        return Ok(InstructionFlow::Next);
                    }
                    _ => {}
                }
                // `#[\NoDiscard]`: the result must be used (or `(void)`).
                if result_slot.is_none()
                    && let CallTarget::User(function_handle) = &pending_call.call_target
                    && let Some(no_discard_note) = &function_handle.get_function().no_discard_note
                {
                    let kind_word = if pending_call.method_context.is_some()
                        && pending_call.function_label.is_none()
                    {
                        "method"
                    } else {
                        "function"
                    };
                    let note_suffix = if no_discard_note.is_empty() {
                        String::new()
                    } else {
                        format!(", {no_discard_note}")
                    };
                    self.diagnostic_items.push(RuntimeDiagnostic::create_warning(format!(
                        "The return value of {kind_word} {}() should either be used or intentionally ignored by casting it as (void){note_suffix}",
                        get_call_label(&pending_call)
                    )));
                }
                let is_constructor_call = current_frame.constructing_slot_items.last().is_some_and(
                    |(_, pending_depth)| {
                        *pending_depth == current_frame.pending_call_items.len() + 1
                    },
                );
                // Most calls hand the result on as it is (no unwrapping and
                // wrapping again of the 88-byte result).
                if !is_constructor_call {
                    return self.perform_call(
                        current_frame,
                        pending_call,
                        *result_slot,
                        line_number,
                    );
                }
                let call_flow =
                    self.perform_call(current_frame, pending_call, *result_slot, line_number)?;
                {
                    match call_flow {
                        InstructionFlow::Enter(mut callee_frame) => {
                            callee_frame.is_constructor_frame = true;
                            return Ok(InstructionFlow::Enter(callee_frame));
                        }
                        InstructionFlow::Next => {
                            current_frame.constructing_slot_items.pop();
                        }
                        _ => {}
                    }
                }
                return Ok(call_flow);
            }
            Instruction::MakeClosure {
                function_index,
                capture_items,
                is_static,
                is_arrow,
                result_slot,
            } => {
                let closure_value = self.make_closure(
                    compiled_function,
                    current_frame,
                    *function_index,
                    capture_items,
                    *is_static,
                    *is_arrow,
                );
                current_frame.temporary_slot_items[*result_slot as usize] = closure_value;
            }
            Instruction::InitDynamicCall { callee_operand } => {
                let callee_value =
                    self.take_operand(compiled_function, current_frame, *callee_operand);
                self.autoload_callable_class(Some(&mut *current_frame), &callee_value)?;
                let pending_call = self.resolve_callable(current_frame, &callee_value)?;
                current_frame.push_pending_call(pending_call);
            }
            Instruction::MakeCallableClosure { result_slot } => {
                let pending_call = current_frame
                    .pending_call_items
                    .pop()
                    .expect("a call is pending");
                let closure_value = self.make_callable_closure(pending_call);
                current_frame.temporary_slot_items[*result_slot as usize] = closure_value;
            }
            Instruction::MakeCallableValue {
                callee_operand,
                result_slot,
            } => {
                let callee_value =
                    self.take_operand(compiled_function, current_frame, *callee_operand);
                let closure_value = match &callee_value {
                    PhpValue::Object(object_handle)
                        if closure_operation::read_closure_data(object_handle).is_some() =>
                    {
                        callee_value.clone()
                    }
                    _ => {
                        self.autoload_callable_class(Some(&mut *current_frame), &callee_value)?;
                        let pending_call = self.resolve_callable(current_frame, &callee_value)?;
                        self.make_callable_closure(pending_call)
                    }
                };
                current_frame.temporary_slot_items[*result_slot as usize] = closure_value;
            }
            Instruction::IssetThis { result_slot } => {
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Bool(current_frame.this_object.is_some());
            }
            Instruction::FetchClosureName { result_slot } => {
                current_frame.temporary_slot_items[*result_slot as usize] = PhpValue::String(
                    PhpString::from(current_frame.closure_label.as_deref().unwrap_or_default()),
                );
            }
            Instruction::JumpIfSendByValue {
                name_index,
                target_index,
            } => {
                let is_by_reference = self
                    .find_send_parameter(compiled_function, current_frame, *name_index)
                    .is_some_and(|(_, parameter_info)| parameter_info.is_by_reference);
                if !is_by_reference {
                    return Ok(InstructionFlow::JumpTo(*target_index));
                }
            }
            Instruction::JumpIfArgumentPassed {
                parameter_index,
                target_index,
            } => {
                if current_frame
                    .passed_parameter_items
                    .get(*parameter_index as usize)
                    .copied()
                    .unwrap_or(false)
                {
                    return Ok(InstructionFlow::JumpTo(*target_index));
                }
            }
            Instruction::BindStatic {
                variable_slot,
                static_index,
                end_index,
            } => {
                let (script_key, function_key) = current_frame.function_handle.get_cache_key();
                if let Some(static_cell) = self.static_cell_map.get(&(
                    script_key,
                    function_key,
                    *static_index,
                    current_frame.static_scope_id,
                )) {
                    *current_frame.get_slot_mut(*variable_slot) =
                        Some(PhpValue::Reference(static_cell.clone()));
                    return Ok(InstructionFlow::JumpTo(*end_index));
                }
            }
            Instruction::InitializeStatic {
                variable_slot,
                static_index,
                value_operand,
            } => {
                let initial_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                let (script_key, function_key) = current_frame.function_handle.get_cache_key();
                // If the initializer called the function again and that
                // call initialized the variable first, its value wins.
                let static_cell = self
                    .static_cell_map
                    .entry((
                        script_key,
                        function_key,
                        *static_index,
                        current_frame.static_scope_id,
                    ))
                    .or_insert_with(|| PhpReference::create_reference(initial_value))
                    .clone();
                *current_frame.get_slot_mut(*variable_slot) =
                    Some(PhpValue::Reference(static_cell));
            }
            Instruction::BindGlobal {
                variable_slot,
                name_index,
            } => {
                let variable_name = read_constant_name(compiled_function, *name_index);
                if !self.pending_superglobal_map.is_empty() {
                    self.define_pending_superglobal(variable_name, current_frame);
                }
                // At the top level, `global $x` is `$x` itself.
                if !current_frame.is_global_scope {
                    let global_cell = self.find_global_cell(variable_name);
                    *current_frame.get_slot_mut(*variable_slot) =
                        Some(PhpValue::Reference(global_cell));
                } else if !matches!(
                    variable_name,
                    b"_GET"
                        | b"_POST"
                        | b"_COOKIE"
                        | b"_FILES"
                        | b"_SERVER"
                        | b"_ENV"
                        | b"_REQUEST"
                        | b"_SESSION"
                        | b"GLOBALS"
                ) && current_frame.get_slot_mut(*variable_slot).is_none()
                {
                    // ... but it is defined (null) from then on, as
                    // php-src's `ZEND_BIND_GLOBAL` fetches it for writing.
                    *current_frame.get_slot_mut(*variable_slot) = Some(PhpValue::Null);
                }
            }
            Instruction::FetchAppendDimension {
                container_operand,
                result_slot,
            } => {
                let container_value = read_operand_quietly(current_frame, *container_operand);
                let fetch_dimension = match container_value.resolve_reference() {
                    PhpValue::Object(object_handle) => {
                        nphp_ext_api::find_property_handler(&object_handle)
                            .and_then(|property_handler| property_handler.fetch_write_dimension)
                            .map(|fetch_dimension| (object_handle, fetch_dimension))
                    }
                    _ => None,
                };
                let result_value = match fetch_dimension {
                    Some((object_handle, fetch_dimension)) => {
                        let hook_result = self
                            .run_property_hook(Some(&mut *current_frame), |native_context| {
                                fetch_dimension(native_context, &object_handle, None)
                            })
                            .transpose();
                        // php-src notes it for an error too.
                        let element_value = match &hook_result {
                            Ok(Some(element_value)) => element_value.clone(),
                            _ => PhpValue::Null,
                        };
                        self.note_indirect_modification(&object_handle, &element_value);
                        hook_result?;
                        element_value
                    }
                    None => PhpValue::Null,
                };
                container_value.drop_engine_copy();
                current_frame.temporary_slot_items[*result_slot as usize] = result_value;
            }
            Instruction::FetchDimension {
                container_operand,
                key_operand,
                fetch_mode,
                result_slot,
            } => {
                let container_value = if matches!(
                    fetch_mode,
                    FetchMode::Quiet
                        | FetchMode::Write
                        | FetchMode::IssetCheck
                        | FetchMode::EmptyCheck
                ) {
                    read_operand_quietly(current_frame, *container_operand)
                } else {
                    self.read_operand(compiled_function, current_frame, *container_operand)
                };
                let key_value = self.read_operand(compiled_function, current_frame, *key_operand);
                let container_value = match container_value {
                    PhpValue::Reference(container_reference) => container_reference.get_value(),
                    plain_value => plain_value,
                };
                let result_value = match &container_value {
                    PhpValue::Object(object_handle) => self.fetch_object_dimension(
                        current_frame,
                        object_handle,
                        &key_value,
                        *fetch_mode,
                        line_number,
                    )?,
                    _ => fetch_dimension(
                        &container_value,
                        &key_value,
                        *fetch_mode,
                        &mut self.diagnostic_items,
                    )?,
                };
                // The container is the engine's copy (php-src reads it in
                // place).
                container_value.drop_engine_copy();
                current_frame.temporary_slot_items[*result_slot as usize] = result_value;
            }
            Instruction::IssetValue {
                value_operand,
                result_slot,
            } => {
                let is_set = !matches!(
                    read_operand_quietly(current_frame, *value_operand),
                    PhpValue::Null
                );
                current_frame.temporary_slot_items[*result_slot as usize] = PhpValue::Bool(is_set);
            }
            Instruction::AssignPath {
                element_path,
                value_operand,
                result_slot,
            } => {
                let path_key_items =
                    self.read_path_key_items(compiled_function, current_frame, element_path);
                let new_value = self.take_operand(compiled_function, current_frame, *value_operand);
                if let PathRoot::Property {
                    object_operand,
                    property_name,
                } = element_path.path_root
                    && element_path.dimension_items.is_empty()
                {
                    // `$o->p = v` (with `__set` when the property is magic).
                    let object_value = read_operand_quietly(current_frame, object_operand);
                    let property_name =
                        self.read_member_name(compiled_function, current_frame, property_name)?;
                    let new_value = self.write_object_property(
                        current_frame,
                        &object_value,
                        &property_name,
                        new_value,
                        line_number,
                    )?;
                    object_value.drop_engine_copy();
                    match result_slot {
                        Some(result_slot) => {
                            current_frame.temporary_slot_items[*result_slot as usize] = new_value;
                        }
                        None => new_value.drop_engine_copy(),
                    }
                    return Ok(InstructionFlow::Next);
                }
                let resolved_root = self.resolve_path_root(
                    compiled_function,
                    current_frame,
                    element_path,
                    RootPurpose::Modify,
                    line_number,
                )?;
                // `A::$x = v` on a typed static property.
                let new_value = match &resolved_root {
                    ResolvedRoot::StaticProperty(static_property)
                        if element_path.dimension_items.is_empty() =>
                    {
                        self.check_static_property_write(
                            current_frame,
                            static_property,
                            &static_property.property_name,
                            new_value,
                        )?
                    }
                    _ => new_value,
                };
                let result_value = self.apply_path_action(
                    current_frame,
                    resolved_root,
                    &path_key_items,
                    false,
                    ObjectPathMode::Assign,
                    line_number,
                    &mut |path_element, diagnostic_items| match path_element {
                        PathElement::Value { element_value, .. } => {
                            *element_value = new_value.clone();
                            Ok(new_value.clone())
                        }
                        PathElement::StringOffset {
                            string_value,
                            string_offset,
                        } => {
                            let new_text = convert_operand_to_string(
                                &new_value,
                                &runtime_setting,
                                diagnostic_items,
                            )?;
                            Ok(assign_string_offset(
                                string_value,
                                string_offset,
                                &new_text,
                                diagnostic_items,
                            )?
                            .map(PhpValue::String)
                            .unwrap_or_default())
                        }
                    },
                )?;
                new_value.drop_engine_copy();
                match result_slot {
                    Some(result_slot) => {
                        current_frame.temporary_slot_items[*result_slot as usize] = result_value;
                    }
                    None => result_value.drop_engine_copy(),
                }
            }
            Instruction::CompoundAssignPath {
                binary_operator,
                element_path,
                value_operand,
                result_slot,
            } => {
                self.warn_undefined_root(compiled_function, current_frame, element_path);
                let path_key_items =
                    self.read_path_key_items(compiled_function, current_frame, element_path);
                let mut right_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                if *binary_operator == BinaryOperator::Concat {
                    right_value =
                        self.prepare_text_operand(current_frame, right_value, line_number)?;
                }
                let resolved_root = self.resolve_path_root(
                    compiled_function,
                    current_frame,
                    element_path,
                    RootPurpose::AssignOperation,
                    line_number,
                )?;
                if let ResolvedRoot::Magic(object_handle, property_name) = resolved_root {
                    // A magic property: read with `__get`, write with
                    // `__set`.
                    let object_value = PhpValue::Object(object_handle);
                    let current_value = self.read_object_property(
                        current_frame,
                        &object_value,
                        &property_name,
                        FetchMode::Read,
                        line_number,
                    )?;
                    let new_value = compute_binary_operation(
                        *binary_operator,
                        &current_value,
                        &right_value,
                        &runtime_setting,
                        &mut self.diagnostic_items,
                    )?;
                    let new_value = self.write_object_property(
                        current_frame,
                        &object_value,
                        &property_name,
                        new_value,
                        line_number,
                    )?;
                    if let Some(result_slot) = result_slot {
                        current_frame.temporary_slot_items[*result_slot as usize] = new_value;
                    }
                    return Ok(InstructionFlow::Next);
                }
                let result_value = self.apply_path_action(
                    current_frame,
                    resolved_root,
                    &path_key_items,
                    false,
                    ObjectPathMode::ReadModifyWrite,
                    line_number,
                    &mut |path_element, diagnostic_items| match path_element {
                        PathElement::Value {
                            element_value,
                            missing_key,
                            ..
                        } => {
                            if let Some(missing_key) = &missing_key {
                                diagnostic_items.push(make_undefined_key_warning(missing_key));
                            }
                            if *binary_operator == BinaryOperator::Concat
                                && let PhpValue::String(right_text) = &right_value
                                && let Some(appended_value) = append_text_in_place(
                                    element_value,
                                    right_text,
                                    result_slot.is_some(),
                                )
                            {
                                return Ok(appended_value);
                            }
                            let new_value = compute_binary_operation(
                                *binary_operator,
                                &element_value.resolve_reference(),
                                &right_value,
                                &runtime_setting,
                                diagnostic_items,
                            )?;
                            *element_value = new_value.clone();
                            Ok(new_value)
                        }
                        PathElement::StringOffset { .. } => Err(ThrownError::create_error(
                            "Error",
                            "Cannot use assign-op operators with string offsets",
                        )),
                    },
                )?;
                if let Some(result_slot) = result_slot {
                    current_frame.temporary_slot_items[*result_slot as usize] = result_value;
                }
            }
            Instruction::StepPath {
                step_kind,
                element_path,
                result_slot,
            } => {
                self.warn_undefined_root(compiled_function, current_frame, element_path);
                let path_key_items =
                    self.read_path_key_items(compiled_function, current_frame, element_path);
                let is_prefix =
                    matches!(step_kind, StepKind::PreIncrement | StepKind::PreDecrement);
                let resolved_root = self.resolve_path_root(
                    compiled_function,
                    current_frame,
                    element_path,
                    RootPurpose::Increment,
                    line_number,
                )?;
                if let ResolvedRoot::Magic(object_handle, property_name) = resolved_root {
                    let object_value = PhpValue::Object(object_handle);
                    let old_value = self.read_object_property(
                        current_frame,
                        &object_value,
                        &property_name,
                        FetchMode::Read,
                        line_number,
                    )?;
                    let new_value = step_value(*step_kind, &old_value, &mut self.diagnostic_items)?;
                    self.property_step_word = Some(
                        if matches!(step_kind, StepKind::PreIncrement | StepKind::PostIncrement) {
                            "increment"
                        } else {
                            "decrement"
                        },
                    );
                    let write_result = self.write_object_property(
                        current_frame,
                        &object_value,
                        &property_name,
                        new_value.clone(),
                        line_number,
                    );
                    self.property_step_word = None;
                    write_result?;
                    if let Some(result_slot) = result_slot {
                        current_frame.temporary_slot_items[*result_slot as usize] =
                            if is_prefix { new_value } else { old_value };
                    }
                    return Ok(InstructionFlow::Next);
                }
                let result_value = self.apply_path_action(
                    current_frame,
                    resolved_root,
                    &path_key_items,
                    false,
                    ObjectPathMode::Indirect,
                    line_number,
                    &mut |path_element, diagnostic_items| match path_element {
                        PathElement::Value {
                            element_value,
                            missing_key,
                            ..
                        } => {
                            if let Some(missing_key) = &missing_key {
                                diagnostic_items.push(make_undefined_key_warning(missing_key));
                            }
                            let old_value = element_value.resolve_reference();
                            let new_value = step_value(*step_kind, &old_value, diagnostic_items)?;
                            *element_value = new_value.clone();
                            Ok(if is_prefix { new_value } else { old_value })
                        }
                        PathElement::StringOffset { .. } => Err(ThrownError::create_error(
                            "Error",
                            "Cannot increment/decrement string offsets",
                        )),
                    },
                )?;
                if let Some(result_slot) = result_slot {
                    current_frame.temporary_slot_items[*result_slot as usize] = result_value;
                }
            }
            Instruction::UnsetPath { element_path } => {
                let path_key_items =
                    self.read_path_key_items(compiled_function, current_frame, element_path);
                if element_path.dimension_items.is_empty() {
                    match element_path.path_root {
                        PathRoot::Property {
                            object_operand,
                            property_name,
                        } => {
                            let object_value = read_operand_quietly(current_frame, object_operand);
                            let property_name = self.read_member_name(
                                compiled_function,
                                current_frame,
                                property_name,
                            )?;
                            self.unset_object_property(
                                current_frame,
                                &object_value,
                                &property_name,
                                line_number,
                            )?;
                        }
                        PathRoot::StaticProperty {
                            class_reference,
                            property_name_index,
                        } => {
                            let runtime_class = self.resolve_class_reference(
                                compiled_function,
                                current_frame,
                                &class_reference,
                            )?;
                            return Err(ThrownError::create_error(
                                "Error",
                                format!(
                                    "Attempt to unset static property {}::${}",
                                    runtime_class.get_name_text(),
                                    String::from_utf8_lossy(read_constant_name(
                                        compiled_function,
                                        property_name_index
                                    ))
                                ),
                            )
                            .into());
                        }
                        PathRoot::DynamicStaticProperty {
                            class_reference,
                            name_operand,
                        } => {
                            let name_value =
                                self.read_operand(compiled_function, current_frame, name_operand);
                            let property_name = self.convert_value_to_text(
                                current_frame,
                                &name_value,
                                line_number,
                            )?;
                            let runtime_class = self.resolve_class_reference(
                                compiled_function,
                                current_frame,
                                &class_reference,
                            )?;
                            return Err(ThrownError::create_error(
                                "Error",
                                format!(
                                    "Attempt to unset static property {}::${}",
                                    runtime_class.get_name_text(),
                                    String::from_utf8_lossy(property_name.get_byte_slice())
                                ),
                            )
                            .into());
                        }
                        PathRoot::Variable(_) => {}
                    }
                    return Ok(InstructionFlow::Next);
                }
                let resolved_root = self.resolve_path_root(
                    compiled_function,
                    current_frame,
                    element_path,
                    RootPurpose::Unset,
                    line_number,
                )?;
                self.apply_path_unset(current_frame, resolved_root, &path_key_items, line_number)?;
            }
            Instruction::AssignReference {
                store_target,
                reference_source,
            } => {
                let php_reference = self.take_reference(
                    compiled_function,
                    current_frame,
                    reference_source,
                    line_number,
                )?;
                self.bind_reference(
                    compiled_function,
                    current_frame,
                    store_target,
                    php_reference,
                    line_number,
                )?;
            }
            Instruction::SendPath {
                element_path,
                name_index,
            } => {
                let is_by_reference = self
                    .find_send_parameter(compiled_function, current_frame, *name_index)
                    .is_some_and(|(_, parameter_info)| parameter_info.is_by_reference);
                let php_value = if is_by_reference {
                    PhpValue::Reference(self.take_reference(
                        compiled_function,
                        current_frame,
                        &ReferenceSource::Path(element_path.clone()),
                        line_number,
                    )?)
                } else {
                    self.read_path_value(
                        compiled_function,
                        current_frame,
                        element_path,
                        line_number,
                    )?
                };
                self.push_argument_value(compiled_function, current_frame, *name_index, php_value)?;
            }
            Instruction::InitArray { result_slot } => {
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::Array(PhpArray::create_empty());
            }
            Instruction::AddArrayElement {
                array_slot,
                key_operand,
                value_operand,
            } => {
                let key_value = key_operand.map(|key_operand| {
                    self.read_operand(compiled_function, current_frame, key_operand)
                });
                let element_value =
                    self.take_operand(compiled_function, current_frame, *value_operand);
                self.add_array_element(current_frame, *array_slot, key_value, element_value)?;
            }
            Instruction::AddArrayReference {
                array_slot,
                key_operand,
                reference_source,
            } => {
                let key_value = key_operand.map(|key_operand| {
                    self.read_operand(compiled_function, current_frame, key_operand)
                });
                let php_reference = self.take_reference(
                    compiled_function,
                    current_frame,
                    reference_source,
                    line_number,
                )?;
                self.add_array_element(
                    current_frame,
                    *array_slot,
                    key_value,
                    PhpValue::Reference(php_reference),
                )?;
            }
            Instruction::AddArraySpread {
                array_slot,
                value_operand,
            } => {
                let spread_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                if let PhpValue::Object(object_handle) = &spread_value
                    && self.is_traversable_object(object_handle)
                {
                    let array_slot = *array_slot;
                    self.walk_traversable(
                        current_frame,
                        object_handle.clone(),
                        line_number,
                        &mut |script_runner, current_frame, key_value, element_value| {
                            let key_value = match key_value {
                                PhpValue::Int(_) => None,
                                PhpValue::String(string_key) => Some(PhpValue::String(string_key)),
                                _ => {
                                    return Err(ThrownError::create_error(
                                        "Error",
                                        "Keys must be of type int|string during array unpacking",
                                    )
                                    .into());
                                }
                            };
                            script_runner.add_array_element(
                                current_frame,
                                array_slot,
                                key_value,
                                element_value,
                            )
                        },
                    )?;
                    return Ok(InstructionFlow::Next);
                }
                let PhpValue::Array(spread_array) = spread_value else {
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Only arrays and Traversables can be unpacked, {} given",
                            spread_value.get_type_name()
                        ),
                    )
                    .into());
                };
                for (array_key, element_value) in spread_array.iterate_entry_items() {
                    let key_value = match array_key {
                        ArrayKey::Int(_) => None,
                        ArrayKey::String(string_key) => Some(PhpValue::String(string_key)),
                    };
                    self.add_array_element(
                        current_frame,
                        *array_slot,
                        key_value,
                        element_value.resolve_reference(),
                    )?;
                }
            }
            Instruction::ForeachStart {
                value_operand,
                iterator_index,
                end_index,
            } => {
                // The loop's iterator holds the value now (as in PHP), so
                // the end of the loop can destroy it.
                let subject_value =
                    self.take_operand(compiled_function, current_frame, *value_operand);
                // Over an iterator or a generator: its methods.
                if let PhpValue::Object(object_handle) = &subject_value
                    && self
                        .get_object_class(object_handle)
                        .ancestor_name_set
                        .contains(&b"traversable"[..])
                {
                    let iterator_object = self.resolve_iterator_object(
                        Some(current_frame),
                        object_handle.clone(),
                        line_number,
                    )?;
                    if Self::is_generator_object(&iterator_object) {
                        self.start_generator_loop(&iterator_object, current_frame, line_number)?;
                    } else {
                        self.call_iterator_method(
                            Some(current_frame),
                            &iterator_object,
                            b"rewind",
                            line_number,
                        )?;
                    }
                    current_frame.iterator_items[*iterator_index as usize] =
                        Some(ForeachIterator::Object {
                            iterator_object,
                            is_first: true,
                        });
                    return Ok(InstructionFlow::Next);
                }
                // Over an object: its properties visible here.
                if let PhpValue::Object(object_handle) = &subject_value
                    && self.get_object_class(object_handle).has_hooked_property
                {
                    return Err(RaisedError::from_stop(RunStop::Unsupported(format!(
                        "nphp: not supported yet: foreach over an object with hooked properties in {} on line {line_number}",
                        self.active_unit_path
                    ))));
                }
                let subject_value = match subject_value {
                    PhpValue::Object(object_handle) => {
                        // The loop holds the object while it runs (the
                        // iterator here holds only its properties).
                        if let Operand::Temporary(temporary_slot) = value_operand {
                            current_frame.temporary_slot_items[*temporary_slot as usize] =
                                PhpValue::Object(object_handle.clone());
                        }
                        let object_handle =
                            self.initialize_lazy_object(Some(current_frame), &object_handle)?;
                        PhpValue::Array(
                            self.collect_visible_properties(&object_handle, current_frame),
                        )
                    }
                    other_value => other_value,
                };
                let PhpValue::Array(array_value) = subject_value else {
                    self.report_foreach_type(&subject_value)?;
                    return Ok(InstructionFlow::JumpTo(*end_index));
                };
                current_frame.iterator_items[*iterator_index as usize] =
                    Some(ForeachIterator::ByValue {
                        array_value,
                        next_position: 0,
                    });
            }
            Instruction::ForeachStartReference {
                reference_source,
                iterator_index,
                end_index,
            } => {
                let container_cell = self.take_reference(
                    compiled_function,
                    current_frame,
                    reference_source,
                    line_number,
                )?;
                let storage_id =
                    container_cell.update_value(|container_value| match container_value {
                        PhpValue::Array(array_value) => {
                            array_value.begin_iteration();
                            Some(array_value.get_storage_id())
                        }
                        _ => None,
                    });
                let Some(storage_id) = storage_id else {
                    let container_value = container_cell.get_value();
                    if let PhpValue::Object(object_handle) = &container_value {
                        // php-src's `zend_user_it_get_iterator()` and the
                        // internal iterators that refuse it (SimpleXML's).
                        let ancestor_name_set =
                            &self.get_object_class(object_handle).ancestor_name_set;
                        if ancestor_name_set.contains(&b"iterator"[..])
                            && !ancestor_name_set.contains(&b"arrayiterator"[..])
                            && !Self::is_generator_object(object_handle)
                        {
                            return Err(ThrownError::create_error(
                                "Error",
                                "An iterator cannot be used with foreach by reference",
                            )
                            .into());
                        }
                        if self
                            .get_object_class(object_handle)
                            .ancestor_name_set
                            .contains(&b"traversable"[..])
                        {
                            return Err(RaisedError::from_stop(RunStop::Unsupported(format!(
                                "nphp: not supported yet: foreach by reference over an iterator in {} on line {line_number}",
                                self.active_unit_path
                            ))));
                        }
                        if self.get_object_class(object_handle).has_hooked_property {
                            return Err(RaisedError::from_stop(RunStop::Unsupported(format!(
                                "nphp: not supported yet: foreach over an object with hooked properties in {} on line {line_number}",
                                self.active_unit_path
                            ))));
                        }
                        let object_handle =
                            self.initialize_lazy_object(Some(current_frame), object_handle)?;
                        let property_key_items = self
                            .collect_visible_properties(&object_handle, current_frame)
                            .iterate_entry_items()
                            .map(|(property_key, _)| property_key)
                            .collect();
                        current_frame.iterator_items[*iterator_index as usize] =
                            Some(ForeachIterator::PropertyReference {
                                object_handle,
                                property_key_items,
                                next_index: 0,
                            });
                        return Ok(InstructionFlow::Next);
                    }
                    self.report_foreach_type(&container_value)?;
                    return Ok(InstructionFlow::JumpTo(*end_index));
                };
                current_frame.iterator_items[*iterator_index as usize] =
                    Some(ForeachIterator::ByReference {
                        container_cell,
                        next_position: 0,
                        storage_id,
                    });
            }
            Instruction::ForeachNext {
                iterator_index,
                value_slot,
                key_slot,
                end_index,
            } => {
                if let Some(ForeachIterator::Object {
                    iterator_object,
                    is_first,
                }) = &mut current_frame.iterator_items[*iterator_index as usize]
                {
                    let iterator_object = iterator_object.clone();
                    let was_first = std::mem::replace(is_first, false);
                    if !was_first {
                        self.call_iterator_method(
                            Some(current_frame),
                            &iterator_object,
                            b"next",
                            line_number,
                        )?;
                    }
                    let is_valid = self.call_iterator_method(
                        Some(current_frame),
                        &iterator_object,
                        b"valid",
                        line_number,
                    )?;
                    if !convert_to_bool(&is_valid, &mut self.diagnostic_items) {
                        current_frame.iterator_items[*iterator_index as usize] = None;
                        return Ok(InstructionFlow::JumpTo(*end_index));
                    }
                    let current_value = self.call_iterator_method(
                        Some(current_frame),
                        &iterator_object,
                        b"current",
                        line_number,
                    )?;
                    current_frame.temporary_slot_items[*value_slot as usize] = current_value;
                    if let Some(key_slot) = key_slot {
                        let current_key = self.call_iterator_method(
                            Some(current_frame),
                            &iterator_object,
                            b"key",
                            line_number,
                        )?;
                        current_frame.temporary_slot_items[*key_slot as usize] = current_key;
                    }
                    return Ok(InstructionFlow::Next);
                }
                let iterator_slot = &mut current_frame.iterator_items[*iterator_index as usize];
                let next_entry = match iterator_slot {
                    Some(ForeachIterator::ByValue {
                        array_value,
                        next_position,
                    }) => {
                        array_value
                            .find_next_position(*next_position)
                            .and_then(|entry_position| {
                                *next_position = entry_position + 1;
                                array_value.get_entry_at_position(entry_position).map(
                                    |(array_key, element_value)| {
                                        (array_key, element_value.resolve_reference())
                                    },
                                )
                            })
                    }
                    Some(ForeachIterator::ByReference {
                        container_cell,
                        next_position,
                        storage_id,
                    }) => {
                        let fetch_result = container_cell.update_value(|container_value| {
                            let PhpValue::Array(array_value) = container_value else {
                                return Err(container_value.clone());
                            };
                            if array_value.get_storage_id() != *storage_id {
                                // A copy of the walked array (copy-on-write)
                                // keeps the position; a different array
                                // starts at its internal pointer.
                                if !array_value.is_copy_of(*storage_id) {
                                    array_value.begin_iteration();
                                    *next_position = array_value.get_pointer_position();
                                }
                                *storage_id = array_value.get_storage_id();
                            }
                            let Some(entry_position) =
                                array_value.find_next_position(*next_position)
                            else {
                                array_value.end_iteration();
                                return Ok(None);
                            };
                            let Some((array_key, _)) =
                                array_value.get_entry_at_position(entry_position)
                            else {
                                return Ok(None);
                            };
                            let element_value = array_value
                                .get_value_mut_at_position(entry_position)
                                .expect("the position was just found");
                            let element_reference = match element_value {
                                PhpValue::Reference(element_reference) => element_reference.clone(),
                                plain_value => {
                                    let element_reference =
                                        PhpReference::create_reference(std::mem::take(plain_value));
                                    *plain_value = PhpValue::Reference(element_reference.clone());
                                    element_reference
                                }
                            };
                            *next_position = entry_position + 1;
                            Ok(Some((array_key, PhpValue::Reference(element_reference))))
                        });
                        match fetch_result {
                            Ok(next_entry) => next_entry,
                            // The variable no longer holds an array.
                            Err(other_value) => {
                                *iterator_slot = None;
                                self.report_foreach_type(&other_value)?;
                                return Ok(InstructionFlow::JumpTo(*end_index));
                            }
                        }
                    }
                    Some(ForeachIterator::PropertyReference {
                        object_handle,
                        property_key_items,
                        next_index,
                    }) => {
                        let mut found_entry = None;
                        while *next_index < property_key_items.len() {
                            let property_key = property_key_items[*next_index].clone();
                            *next_index += 1;
                            let property_reference =
                                object_handle.update_property_table(|property_table| {
                                    let table_key =
                                        find_property_table_key(property_table, &property_key)?;
                                    let property_value =
                                        property_table.get_value_mut(&table_key)?;
                                    Some(match property_value {
                                        PhpValue::Reference(property_reference) => {
                                            property_reference.clone()
                                        }
                                        plain_value => {
                                            let property_reference = PhpReference::create_reference(
                                                std::mem::take(plain_value),
                                            );
                                            *plain_value =
                                                PhpValue::Reference(property_reference.clone());
                                            property_reference
                                        }
                                    })
                                });
                            if let Some(property_reference) = property_reference {
                                found_entry =
                                    Some((property_key, PhpValue::Reference(property_reference)));
                                break;
                            }
                        }
                        found_entry
                    }
                    Some(ForeachIterator::Object { .. }) => unreachable!("handled above"),
                    None => None,
                };
                let Some((array_key, element_value)) = next_entry else {
                    current_frame.iterator_items[*iterator_index as usize] = None;
                    return Ok(InstructionFlow::JumpTo(*end_index));
                };
                current_frame.temporary_slot_items[*value_slot as usize] = element_value;
                if let Some(key_slot) = key_slot {
                    current_frame.temporary_slot_items[*key_slot as usize] = match array_key {
                        ArrayKey::Int(int_key) => PhpValue::Int(int_key),
                        ArrayKey::String(string_key) => PhpValue::String(string_key),
                    };
                }
            }
            Instruction::ForeachFree { iterator_index } => {
                let finished_iterator =
                    current_frame.iterator_items[*iterator_index as usize].take();
                if let Some(ForeachIterator::ByReference { container_cell, .. }) =
                    &finished_iterator
                {
                    container_cell.update_value(|container_value| {
                        if let PhpValue::Array(array_value) = container_value {
                            array_value.end_iteration();
                        }
                    });
                }
                drop(finished_iterator);
            }
            Instruction::FetchUnitPath {
                is_directory,
                result_slot,
            } => {
                let unit_path = self.get_unit_path(&current_frame.function_handle);
                let path_text = if *is_directory {
                    std::path::Path::new(unit_path)
                        .parent()
                        .map(|parent_path| parent_path.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    unit_path.to_string()
                };
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::from(path_text.as_str());
            }
            Instruction::BuildString {
                part_items,
                result_slot,
            } => {
                let mut joined_string = PhpString::create_empty();
                for part_operand in part_items {
                    let part_value =
                        self.read_operand(compiled_function, current_frame, *part_operand);
                    let part_string =
                        self.convert_value_to_text(current_frame, &part_value, line_number)?;
                    joined_string.append_byte_slice(part_string.get_byte_slice());
                }
                current_frame.temporary_slot_items[*result_slot as usize] =
                    PhpValue::String(joined_string);
            }
            Instruction::Include {
                include_kind,
                path_operand,
                result_slot,
            } => {
                let path_value = self.read_operand(compiled_function, current_frame, *path_operand);
                let path_string =
                    self.convert_value_to_text(current_frame, &path_value, line_number)?;
                return self.include_file(
                    current_frame,
                    *include_kind,
                    path_string,
                    *result_slot,
                    line_number,
                );
            }
            Instruction::DeclareClass { .. }
            | Instruction::NewObject { .. }
            | Instruction::FetchThis { .. }
            | Instruction::InitMethodCall { .. }
            | Instruction::InitStaticCall { .. }
            | Instruction::FetchProperty { .. }
            | Instruction::IssetProperty { .. }
            | Instruction::FetchStaticProperty { .. }
            | Instruction::FetchDynamicStaticProperty { .. }
            | Instruction::FetchClassConstant { .. }
            | Instruction::FetchClassName { .. }
            | Instruction::InstanceOf { .. }
            | Instruction::CloneObject { .. }
            | Instruction::InitParentHookCall { .. } => {
                return self.run_object_instruction(
                    compiled_function,
                    current_frame,
                    instruction,
                    line_number,
                );
            }
            Instruction::JumpIfNull {
                value_operand,
                result_slot,
                end_index,
                is_quiet,
            } => {
                let php_value = if *is_quiet {
                    read_operand_quietly(current_frame, *value_operand)
                } else {
                    self.read_operand(compiled_function, current_frame, *value_operand)
                };
                if matches!(php_value, PhpValue::Null) {
                    current_frame.temporary_slot_items[*result_slot as usize] = PhpValue::Null;
                    return Ok(InstructionFlow::JumpTo(*end_index));
                }
            }
            Instruction::ThrowUnhandledMatch { value_operand } => {
                let subject_value =
                    self.read_operand(compiled_function, current_frame, *value_operand);
                let case_text = match &subject_value {
                    PhpValue::Object(object_handle) => format!(
                        "of type {}",
                        self.get_object_class(object_handle).get_name_text()
                    ),
                    PhpValue::Array(_) => "of type array".to_string(),
                    scalar_value => self.format_trace_value(scalar_value),
                };
                return Err(ThrownError::create_error(
                    "UnhandledMatchError",
                    format!("Unhandled match case {case_text}"),
                )
                .into());
            }
            Instruction::ReleaseTemporary { temporary_slot } => {
                let released_value = std::mem::take(
                    &mut current_frame.temporary_slot_items[*temporary_slot as usize],
                );
                drop(released_value);
            }
            Instruction::BeginSilence => self.begin_silence(),
            Instruction::EndSilence => self.end_silence(),
            Instruction::Exit { value_operand } => {
                let exit_code = match value_operand {
                    None => 0,
                    Some(value_operand) => {
                        match self.read_operand(compiled_function, current_frame, *value_operand) {
                            PhpValue::Int(exit_status) => exit_status as u8,
                            other_value => {
                                let message_text = convert_operand_to_string(
                                    &other_value,
                                    &runtime_setting,
                                    &mut self.diagnostic_items,
                                )?;
                                if !self.write_output_bytes(message_text.get_byte_slice()) {
                                    return Ok(InstructionFlow::Stop(RunStop::OutputClosed));
                                }
                                0
                            }
                        }
                    }
                };
                return Ok(InstructionFlow::Stop(RunStop::Exited(exit_code)));
            }
            Instruction::Yield {
                key_operand,
                value_operand,
                ..
            } => {
                let yielded_key = key_operand.map(|key_operand| {
                    self.take_operand(compiled_function, current_frame, key_operand)
                        .resolve_reference()
                });
                let yielded_value = match value_operand {
                    Some(value_operand) => self
                        .take_operand(compiled_function, current_frame, *value_operand)
                        .resolve_reference(),
                    None => PhpValue::Null,
                };
                return Ok(InstructionFlow::Yield(yielded_key, yielded_value));
            }
            Instruction::YieldFrom { source_operand, .. } => {
                let source_value =
                    self.take_operand(compiled_function, current_frame, *source_operand);
                return Ok(InstructionFlow::YieldFrom(source_value));
            }
            Instruction::FetchVariableVariable { .. }
            | Instruction::BindVariableVariable { .. }
            | Instruction::UnsetVariableVariable { .. }
            | Instruction::AssignVariableReference { .. }
            | Instruction::FetchGlobalsArray { .. }
            | Instruction::Eval { .. } => {
                return self.run_dynamic_instruction(
                    compiled_function,
                    current_frame,
                    instruction,
                    line_number,
                );
            }
            Instruction::Throw { .. }
            | Instruction::CatchException { .. }
            | Instruction::Rethrow
            | Instruction::JumpViaFinally { .. }
            | Instruction::ReturnViaFinally { .. }
            | Instruction::FinallyEnd { .. } => {
                return self.run_exception_instruction(
                    compiled_function,
                    current_frame,
                    instruction,
                );
            }
            Instruction::CallNative { native_index } => {
                return self.run_native_call(current_frame, *native_index);
            }
            Instruction::Return { value_operand } => {
                let return_value = value_operand.map(|value_operand| {
                    self.take_operand(compiled_function, current_frame, value_operand)
                });
                let return_value = self.check_return_type(current_frame, return_value)?;
                return Ok(InstructionFlow::Return(return_value));
            }
            Instruction::AssertCheck {
                result_slot,
                end_index,
            } => {
                let assertion_level = self
                    .read_any_ini_value("zend.assertions")
                    .map(|level_text| {
                        level_text
                            .convert_to_lossy_text()
                            .trim()
                            .parse::<i64>()
                            .unwrap_or(0)
                    })
                    .unwrap_or(1);
                if assertion_level <= 0 {
                    current_frame.temporary_slot_items[*result_slot as usize] =
                        PhpValue::Bool(true);
                    return Ok(InstructionFlow::JumpTo(*end_index));
                }
            }
            Instruction::ReturnReference { reference_source } => {
                let reference_cell = self.take_reference(
                    compiled_function,
                    current_frame,
                    reference_source,
                    line_number,
                )?;
                // The type is checked on the value; a coerced value is
                // returned as a value.
                let plain_value = reference_cell.get_value();
                let checked_value =
                    self.check_return_type(current_frame, Some(plain_value.clone()))?;
                let is_unchanged = match (&checked_value, &plain_value) {
                    (PhpValue::Int(checked_int), PhpValue::Int(plain_int)) => {
                        checked_int == plain_int
                    }
                    (PhpValue::String(_), PhpValue::String(_))
                    | (PhpValue::Array(_), PhpValue::Array(_))
                    | (PhpValue::Object(_), PhpValue::Object(_))
                    | (PhpValue::Null, PhpValue::Null)
                    | (PhpValue::Bool(_), PhpValue::Bool(_))
                    | (PhpValue::Float(_), PhpValue::Float(_))
                    | (PhpValue::Resource(_), PhpValue::Resource(_)) => true,
                    _ => false,
                };
                if !is_unchanged {
                    return Ok(InstructionFlow::Return(checked_value));
                }
                return Ok(InstructionFlow::Return(PhpValue::Reference(reference_cell)));
            }
        }
        Ok(InstructionFlow::Next)
    }

    /// Makes the call `pending_call`: a new frame for a PHP function, or
    /// the built-in's work done right away.
    #[inline]
    fn perform_call(
        &mut self,
        current_frame: &mut CallFrame,
        pending_call: PendingCall,
        result_slot: Option<u32>,
        call_line: u32,
    ) -> Result<InstructionFlow, RaisedError> {
        // A built-in function that calls code (a callback, a handler
        // method) calls it from where the built-in was called.
        let is_internal_caller =
            *current_frame.function_handle.unit_path == *native_extension::STUB_UNIT_PATH;
        let caller_path = if is_internal_caller {
            current_frame.call_path.clone()
        } else {
            current_frame.function_handle.unit_path.clone()
        };
        let is_caller_strict = current_frame.function_handle.get_function().is_strict;
        Ok(
            match self.prepare_call(
                CallerInfo {
                    caller_path,
                    is_caller_strict,
                    is_internal_caller,
                },
                pending_call,
                result_slot,
                call_line,
                Some(current_frame),
            )? {
                CallStart::Value(Some(result_value)) => {
                    if let Some(result_slot) = result_slot {
                        current_frame.temporary_slot_items[result_slot as usize] = result_value;
                    }
                    InstructionFlow::Next
                }
                CallStart::Value(None) => InstructionFlow::Stop(RunStop::OutputClosed),
                CallStart::Frame(callee_frame) => InstructionFlow::Enter(callee_frame),
                CallStart::FrameWithError(callee_frame, raised_error, error_line) => {
                    InstructionFlow::EnterAndRaise(callee_frame, raised_error, error_line)
                }
            },
        )
    }

    /// Starts the call `pending_call`: a new frame for a PHP function
    /// (with its arguments bound to the parameters), or the built-in's
    /// work done right away. `caller_path` is the calling file, for
    /// messages.
    fn prepare_call(
        &mut self,
        caller_info: CallerInfo,
        mut pending_call: PendingCall,
        result_slot: Option<u32>,
        call_line: u32,
        caller_frame: Option<&mut CallFrame>,
    ) -> Result<CallStart, RaisedError> {
        let CallerInfo {
            caller_path,
            is_caller_strict,
            is_internal_caller,
        } = caller_info;
        if let Some(magic_name) = pending_call.magic_name.take() {
            // `__call($name, $arguments)`: the arguments become an array.
            let mut argument_array = PhpArray::create_empty();
            for argument_value in std::mem::take(&mut pending_call.positional_items) {
                let _ = argument_array.push_value(argument_value.resolve_reference());
            }
            for (argument_name, argument_value) in std::mem::take(&mut pending_call.named_items) {
                argument_array.set_value(
                    ArrayKey::String(PhpString::from(&argument_name[..])),
                    argument_value.resolve_reference(),
                );
            }
            pending_call.positional_items = vec![
                PhpValue::String(magic_name),
                PhpValue::Array(argument_array),
            ];
        }
        match pending_call.call_target.clone() {
            CallTarget::Builtin(builtin_function) => {
                let call_result = self.call_builtin_function(
                    builtin_function,
                    &pending_call,
                    call_line,
                    caller_frame,
                );
                // The arguments are copies of the caller's values (php-src
                // frees them with `zval_ptr_dtor_nogc()`).
                for argument_value in pending_call.positional_items.drain(..) {
                    argument_value.drop_engine_copy();
                }
                self.frame_pool
                    .keep_argument_items(std::mem::take(&mut pending_call.positional_items));
                for (_, argument_value) in pending_call.named_items.drain(..) {
                    argument_value.drop_engine_copy();
                }
                Ok(CallStart::Value(call_result?))
            }
            CallTarget::Discard => Ok(CallStart::Value(Some(PhpValue::Null))),
            CallTarget::StoredProperty { table_key, is_set } => {
                let this_object = pending_call
                    .method_context
                    .as_ref()
                    .and_then(|method_context| method_context.this_object.clone())
                    .expect("a property hook has $this");
                if is_set {
                    let new_value = pending_call
                        .positional_items
                        .first()
                        .map(PhpValue::resolve_reference)
                        .unwrap_or_default();
                    this_object.write_property(table_key, new_value.clone());
                    return Ok(CallStart::Value(Some(new_value)));
                }
                Ok(CallStart::Value(Some(
                    this_object
                        .read_property(&table_key)
                        .map(|property_value| property_value.resolve_reference())
                        .unwrap_or_default(),
                )))
            }
            CallTarget::User(function_handle) => {
                if let Some(deprecation_note) = &function_handle.get_function().deprecation_note {
                    let kind_word = if pending_call.method_context.is_some()
                        && pending_call.function_label.is_none()
                    {
                        "Method"
                    } else {
                        "Function"
                    };
                    self.diagnostic_items.push(RuntimeDiagnostic {
                        // A built-in function's deprecation is E_DEPRECATED.
                        diagnostic_level: if function_handle.get_function().is_internal {
                            nphp_runtime::DiagnosticLevel::Deprecated
                        } else {
                            nphp_runtime::DiagnosticLevel::UserDeprecated
                        },
                        diagnostic_message: format!(
                            "{kind_word} {}() is deprecated{}",
                            get_call_label(&pending_call),
                            format_deprecation_suffix(deprecation_note)
                        ),
                    });
                }
                let parameter_items = &function_handle.get_function().parameter_items;
                let mut callee_frame = self.create_call_frame(
                    function_handle.clone(),
                    result_slot,
                    caller_path.clone(),
                    call_line,
                );
                callee_frame.trace_argument_items.extend(
                    pending_call.positional_items.iter().enumerate().map(
                        |(argument_position, argument_value)| match parameter_items
                            .get(argument_position)
                            .filter(|parameter_info| !parameter_info.is_variadic)
                        {
                            Some(parameter_info) => {
                                TraceArgument::create_parameter(parameter_info.variable_slot)
                            }
                            None => TraceArgument::create_positional(argument_value.clone()),
                        },
                    ),
                );
                // The label ("Class::method") is only needed for messages:
                // it is built when one is written.
                let label_scope_class = pending_call
                    .method_context
                    .as_ref()
                    .map(|method_context| method_context.scope_class.clone());
                let fixed_label = pending_call.function_label.clone();
                let make_function_label = || -> String {
                    if let Some(fixed_label) = &fixed_label {
                        return fixed_label.to_string();
                    }
                    let function_name =
                        String::from_utf8_lossy(&function_handle.get_function().function_name)
                            .into_owned();
                    match &label_scope_class {
                        Some(scope_class) => {
                            format!("{}::{function_name}", scope_class.get_name_text())
                        }
                        None => function_name,
                    }
                };
                if let Some(method_context) = pending_call.method_context.take() {
                    callee_frame.this_object = method_context.this_object;
                    callee_frame.scope_class = Some(method_context.scope_class);
                    callee_frame.static_class = Some(method_context.static_class);
                    callee_frame.static_scope_id = method_context.static_scope_id;
                    callee_frame.hook_property_name = method_context.hook_property_name;
                }
                callee_frame.closure_label = pending_call.function_label.clone();
                if !pending_call.captured_items.is_empty() {
                    for (target_slot, captured_value) in
                        std::mem::take(&mut pending_call.captured_items)
                    {
                        callee_frame.variable_slot_items[target_slot as usize] =
                            Some(captured_value);
                    }
                }
                let compiled_function = function_handle.get_function();
                let parameter_items = &compiled_function.parameter_items;
                let variadic_parameter = parameter_items
                    .last()
                    .filter(|parameter_info| parameter_info.is_variadic);
                let fixed_count = parameter_items.len() - usize::from(variadic_parameter.is_some());
                // Only a variadic function gets the array (an empty array
                // is an allocation).
                let mut variadic_array = variadic_parameter.map(|_| PhpArray::create_empty());
                let passed_count = pending_call.positional_items.len();
                let mut positional_items = std::mem::take(&mut pending_call.positional_items);
                for (argument_index, argument_value) in positional_items.drain(..).enumerate() {
                    if argument_index < fixed_count {
                        let parameter_info = &parameter_items[argument_index];
                        callee_frame.variable_slot_items[parameter_info.variable_slot as usize] =
                            Some(prepare_parameter_value(parameter_info, argument_value));
                        callee_frame.passed_parameter_items[argument_index] = true;
                    } else if let Some(variadic_info) = variadic_parameter {
                        let _ = variadic_array
                            .get_or_insert_with(PhpArray::create_empty)
                            .push_value(prepare_parameter_value(variadic_info, argument_value));
                    }
                }
                self.frame_pool.keep_argument_items(positional_items);
                let has_named_argument = !pending_call.named_items.is_empty();
                for (argument_name, argument_value) in pending_call.named_items {
                    let parameter_position =
                        parameter_items[..fixed_count]
                            .iter()
                            .position(|parameter_info| {
                                *parameter_info.parameter_name == *argument_name
                            });
                    match parameter_position {
                        Some(parameter_position) => {
                            if callee_frame.passed_parameter_items[parameter_position] {
                                return Err(ThrownError::create_error(
                                    "Error",
                                    format!(
                                        "Named parameter ${} overwrites previous argument",
                                        String::from_utf8_lossy(&argument_name)
                                    ),
                                )
                                .into());
                            }
                            let parameter_info = &parameter_items[parameter_position];
                            callee_frame.variable_slot_items
                                [parameter_info.variable_slot as usize] =
                                Some(prepare_parameter_value(parameter_info, argument_value));
                            callee_frame.passed_parameter_items[parameter_position] = true;
                        }
                        None => match variadic_parameter {
                            Some(variadic_info) => variadic_array
                                .get_or_insert_with(PhpArray::create_empty)
                                .set_value(
                                    ArrayKey::String(PhpString::from(&argument_name[..])),
                                    prepare_parameter_value(variadic_info, argument_value),
                                ),
                            None => {
                                return Err(ThrownError::create_error(
                                    "Error",
                                    format!(
                                        "Unknown named parameter ${}",
                                        String::from_utf8_lossy(&argument_name)
                                    ),
                                )
                                .into());
                            }
                        },
                    }
                }
                if has_named_argument {
                    // With named arguments, traces list the arguments in
                    // parameter order, with NULL for skipped ones.
                    let last_passed = (0..fixed_count).rev().find(|parameter_position| {
                        callee_frame.passed_parameter_items[*parameter_position]
                    });
                    let mut ordered_argument_items: Vec<TraceArgument> = (0..last_passed
                        .map_or(0, |last_position| last_position + 1))
                        .map(|parameter_position| {
                            TraceArgument::create_parameter(
                                parameter_items[parameter_position].variable_slot,
                            )
                        })
                        .collect();
                    ordered_argument_items.extend(
                        variadic_array
                            .iter()
                            .flat_map(|variadic_array| variadic_array.iterate_entry_items())
                            .map(|(array_key, element_value)| TraceArgument {
                                argument_name: match array_key {
                                    ArrayKey::String(string_key) => {
                                        Some(string_key.get_byte_slice().to_vec())
                                    }
                                    ArrayKey::Int(_) => None,
                                },
                                argument_value: element_value.resolve_reference(),
                                parameter_slot: None,
                                is_sensitive: false,
                            }),
                    );
                    callee_frame.trace_argument_items = ordered_argument_items;
                }
                if let Some(variadic_info) = variadic_parameter {
                    callee_frame.variable_slot_items[variadic_info.variable_slot as usize] =
                        Some(PhpValue::Array(variadic_array.unwrap_or_default()));
                    callee_frame.passed_parameter_items[fixed_count] = true;
                }
                if parameter_items
                    .iter()
                    .any(|parameter_info| parameter_info.is_sensitive)
                {
                    hide_sensitive_arguments(
                        &mut callee_frame.trace_argument_items,
                        parameter_items,
                    );
                }
                if compiled_function.is_internal
                    && let Some(error_message) = check_internal_argument_count(
                        &make_function_label,
                        parameter_items,
                        passed_count,
                        has_named_argument,
                    )
                {
                    let raised_error = RaisedError::from(ThrownError::create_error(
                        "ArgumentCountError",
                        error_message,
                    ));
                    return Ok(CallStart::FrameWithError(
                        callee_frame,
                        raised_error,
                        call_line,
                    ));
                }
                let missing_position = (0..fixed_count).find(|parameter_position| {
                    !callee_frame.passed_parameter_items[*parameter_position]
                        && !parameter_items[*parameter_position].is_optional
                });
                if let Some(missing_position) = missing_position {
                    let function_name = make_function_label();
                    let error_message = if has_named_argument {
                        format!(
                            "{function_name}(): Argument #{} (${}) not passed",
                            missing_position + 1,
                            String::from_utf8_lossy(
                                &parameter_items[missing_position].parameter_name
                            )
                        )
                    } else {
                        let required_count = parameter_items
                            .iter()
                            .filter(|parameter_info| !parameter_info.is_optional)
                            .count();
                        let amount_word = if required_count == parameter_items.len() {
                            "exactly"
                        } else {
                            "at least"
                        };
                        // A call from a built-in function (`ReflectionClass::
                        // newInstance()`) has no caller line, as in php-src.
                        if is_internal_caller {
                            format!(
                                "Too few arguments to function {function_name}(), {passed_count} passed and {amount_word} {required_count} expected"
                            )
                        } else {
                            format!(
                                "Too few arguments to function {function_name}(), {passed_count} passed in {caller_path} on line {call_line} and {amount_word} {required_count} expected"
                            )
                        }
                    };
                    let error_line = parameter_items[missing_position].line_number;
                    let raised_error = RaisedError::from(ThrownError::create_error(
                        "ArgumentCountError",
                        error_message,
                    ));
                    return Ok(CallStart::FrameWithError(
                        callee_frame,
                        raised_error,
                        error_line,
                    ));
                }
                let is_generator = function_handle.get_function().is_generator;
                if let Some((raised_error, error_line)) = self.check_argument_types(
                    caller_frame,
                    &mut callee_frame,
                    &type_operation::ArgumentCheck {
                        make_function_label: &make_function_label,
                        caller_path: &caller_path,
                        call_line,
                        is_strict: is_caller_strict,
                    },
                )? {
                    return Ok(CallStart::FrameWithError(
                        callee_frame,
                        raised_error,
                        error_line,
                    ));
                }
                // A generator function's call makes a `Generator`; its body
                // runs when the generator is used.
                if is_generator {
                    let generator_object =
                        self.create_generator(callee_frame, make_function_label());
                    return Ok(CallStart::Value(Some(PhpValue::Object(generator_object))));
                }
                Ok(CallStart::Frame(callee_frame))
            }
        }
    }

    /// `include` and friends: finds the file, compiles it as its own unit
    /// and starts running it with the current variables.
    fn include_file(
        &mut self,
        current_frame: &mut CallFrame,
        include_kind: IncludeKind,
        path_string: PhpString,
        result_slot: u32,
        line_number: u32,
    ) -> Result<InstructionFlow, RaisedError> {
        let include_keyword = include_kind.get_keyword_text();
        let path_text = path_string.convert_to_lossy_text();
        if path_text.is_empty() {
            return Err(ThrownError::create_error("ValueError", "Path must not be empty").into());
        }
        let is_once = matches!(
            include_kind,
            IncludeKind::IncludeOnce | IncludeKind::RequireOnce
        );
        // A path a user stream wrapper serves is read through it.
        let check_included = |script_runner: &ScriptRunner, known_path: &[u8]| {
            use std::os::unix::ffi::OsStrExt;
            is_once
                && script_runner
                    .included_path_set
                    .contains(std::path::Path::new(std::ffi::OsStr::from_bytes(
                        known_path,
                    )))
        };
        if let Some(wrapper_source) = self.read_wrapper_include(
            current_frame,
            include_keyword,
            path_string.get_byte_slice(),
            &check_included,
        )? {
            let Some((known_path, source_code)) = wrapper_source else {
                return self.fail_include(current_frame, include_kind, &path_text, result_slot);
            };
            let Some(source_code) = source_code else {
                current_frame.temporary_slot_items[result_slot as usize] = PhpValue::Bool(true);
                return Ok(InstructionFlow::Next);
            };
            use std::os::unix::ffi::OsStrExt;
            let full_path = std::path::PathBuf::from(std::ffi::OsStr::from_bytes(&known_path));
            if self.included_path_set.insert(full_path.clone()) {
                self.included_path_items.push(full_path.clone());
            }
            let unit_path: Rc<str> = Rc::from(full_path.to_string_lossy().as_ref());
            return self.compile_included_source(
                current_frame,
                include_keyword,
                unit_path,
                &source_code,
                result_slot,
                line_number,
                None,
            );
        }
        let Some(full_path) = resolve_include_path(
            self.file_access.as_ref(),
            &path_text,
            &current_frame.function_handle.unit_path,
            self.get_include_path(),
        ) else {
            self.diagnostic_items.push(RuntimeDiagnostic::create_warning(format!(
                "{include_keyword}({path_text}): Failed to open stream: No such file or directory"
            )));
            return self.fail_include(current_frame, include_kind, &path_text, result_slot);
        };
        if is_once && self.included_path_set.contains(&full_path) {
            current_frame.temporary_slot_items[result_slot as usize] = PhpValue::Bool(true);
            return Ok(InstructionFlow::Next);
        }
        if self.included_path_set.insert(full_path.clone()) {
            self.included_path_items.push(full_path.clone());
        }
        let unit_path: Rc<str> = Rc::from(full_path.to_string_lossy().as_ref());
        // A file compiled ahead of time (a site's bundles) runs its unit.
        if let Some(compiled_script) = self.find_precompiled_unit(&full_path) {
            nphp_ext_api::php_stream::consume_stream_id();
            self.keep_loaded_unit(&compiled_script);
            return self.enter_compiled_unit(
                current_frame,
                compiled_script,
                unit_path,
                include_keyword,
                result_slot,
                line_number,
            );
        }
        // A server worker keeps compiled files between requests.
        let (cached_unit, file_stamp) = crate::unit_cache::find_cached_unit(&full_path);
        if let Some(compiled_script) = cached_unit {
            nphp_ext_api::php_stream::consume_stream_id();
            self.keep_loaded_unit(&compiled_script);
            return self.enter_compiled_unit(
                current_frame,
                compiled_script,
                unit_path,
                include_keyword,
                result_slot,
                line_number,
            );
        }
        let source_code = match self.file_access.read_file_bytes(&full_path) {
            Ok(source_code) => {
                // php-src opens the file as a stream.
                nphp_ext_api::php_stream::consume_stream_id();
                source_code
            }
            Err(_) => {
                self.diagnostic_items
                    .push(RuntimeDiagnostic::create_warning(format!(
                        "{include_keyword}({path_text}): Failed to open stream: Permission denied"
                    )));
                current_frame.temporary_slot_items[result_slot as usize] = PhpValue::Bool(false);
                return Ok(InstructionFlow::Next);
            }
        };
        self.compile_included_source(
            current_frame,
            include_keyword,
            unit_path,
            &source_code,
            result_slot,
            line_number,
            file_stamp.map(|file_stamp| (full_path.as_path(), file_stamp)),
        )
    }

    /// An `include` that couldn't open its file: `require` stops with an
    /// error, `include` warns and gives false.
    fn fail_include(
        &mut self,
        current_frame: &mut CallFrame,
        include_kind: IncludeKind,
        path_text: &str,
        result_slot: u32,
    ) -> Result<InstructionFlow, RaisedError> {
        let include_keyword = include_kind.get_keyword_text();
        if matches!(
            include_kind,
            IncludeKind::Require | IncludeKind::RequireOnce
        ) {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Failed opening required '{path_text}' (include_path='{}')",
                    self.get_include_path()
                ),
            )
            .into());
        }
        self.diagnostic_items.push(RuntimeDiagnostic::create_warning(format!(
            "{include_keyword}(): Failed opening '{path_text}' for inclusion (include_path='{}')",
            self.get_include_path()
        )));
        current_frame.temporary_slot_items[result_slot as usize] = PhpValue::Bool(false);
        Ok(InstructionFlow::Next)
    }

    /// The rest of `include`: compiles the file's source and starts
    /// running it. With `cache_target` (the file and its stamp), the
    /// compiled unit is kept for the next requests of a server worker.
    #[allow(clippy::too_many_arguments)]
    fn compile_included_source(
        &mut self,
        current_frame: &mut CallFrame,
        include_keyword: &'static str,
        unit_path: Rc<str>,
        source_code: &[u8],
        result_slot: u32,
        line_number: u32,
        cache_target: Option<(&std::path::Path, crate::unit_cache::FileStamp)>,
    ) -> Result<InstructionFlow, RaisedError> {
        let precompiled_unit = self.find_precompiled_unit(std::path::Path::new(&*unit_path));
        if let Some(compiled_script) = precompiled_unit {
            self.keep_loaded_unit(&compiled_script);
            return self.enter_compiled_unit(
                current_frame,
                compiled_script,
                unit_path,
                include_keyword,
                result_slot,
                line_number,
            );
        }
        if let Some(compiled_script) = self.find_reusable_unit(&unit_path, source_code) {
            return self.enter_compiled_unit(
                current_frame,
                compiled_script,
                unit_path,
                include_keyword,
                result_slot,
                line_number,
            );
        }
        let mut parse_result = nphp_syntax::parse_source(source_code);
        if let Some(first_error) = parse_result.error_items.first() {
            let error_line = nphp_syntax::LineIndex::new(source_code)
                .find_line_column(first_error.source_span.start_offset)
                .0;
            if first_error.is_compile_error && first_error.has_stack_trace {
                let trace_text = self.format_trace_text(None, current_frame);
                return Ok(InstructionFlow::Stop(RunStop::Fatal(
                    first_error.error_message.clone(),
                    error_line,
                    trace_text,
                    unit_path,
                )));
            }
            if first_error.is_compile_error {
                self.write_error_report(crate::error_output::ErrorReport {
                    level_label: "Fatal error",
                    error_message: &first_error.error_message,
                    script_path: &unit_path,
                    line_number: error_line,
                    trace_text: None,
                });
                return Ok(InstructionFlow::Stop(RunStop::Exited(255)));
            }
            // A syntax error in an included file is a `ParseError`
            // exception, as in `eval`.
            let thrown_object = self.create_error_object(
                &crate::value_operation::ThrownError::create_error(
                    "ParseError",
                    first_error.error_message.clone(),
                ),
                None,
                current_frame,
                line_number,
            );
            thrown_object.write_property(
                PhpString::from("\0*\0file"),
                PhpValue::String(PhpString::from(&*unit_path)),
            );
            thrown_object.write_property(
                PhpString::from("\0*\0line"),
                PhpValue::Int(i64::from(error_line)),
            );
            return Err(RaisedError::from_object(thrown_object));
        }
        // PHP 8 skips the `#!` line of an included file too.
        parse_result.source_file.skip_shebang_line();
        let (compile_result, unit_size) = crate::unit_cache::measure_unit_size(|| {
            crate::unit_check::compile_unit(
                &parse_result.source_file,
                source_code,
                &unit_path,
                self.vm_setting.is_unit_round_trip,
            )
            .map(Arc::new)
        });
        let compiled_script = match compile_result {
            Ok(compiled_script) => {
                if let Some((file_path, file_stamp)) = cache_target {
                    crate::unit_cache::store_cached_unit(
                        file_path,
                        file_stamp,
                        compiled_script.clone(),
                        unit_size,
                    );
                }
                self.keep_loaded_unit(&compiled_script);
                self.remember_reusable_unit(&unit_path, source_code, &compiled_script);
                compiled_script
            }
            Err(nphp_compiler::CompileError::Fatal {
                error_message,
                line_number: error_line,
            }) => {
                return Ok(InstructionFlow::Stop(RunStop::Fatal(
                    error_message,
                    error_line,
                    "#0 {main}".to_string(),
                    unit_path,
                )));
            }
            Err(nphp_compiler::CompileError::Unsupported {
                feature_name,
                line_number: error_line,
            }) => {
                return Ok(InstructionFlow::Stop(RunStop::Unsupported(format!(
                    "nphp: not supported yet: {feature_name} in {unit_path} on line {error_line}"
                ))));
            }
        };
        self.enter_compiled_unit(
            current_frame,
            compiled_script,
            unit_path,
            include_keyword,
            result_slot,
            line_number,
        )
    }

    /// The unit of a file compiled ahead of time, from the file tree (see
    /// `FileAccess::find_precompiled_unit`).
    fn find_precompiled_unit(&self, full_path: &std::path::Path) -> Option<Arc<CompiledScript>> {
        self.file_access
            .find_precompiled_unit(full_path)?
            .downcast::<CompiledScript>()
            .ok()
    }

    /// Keeps a unit until the request ends (see `loaded_unit_items`), once.
    /// A unit entered again (a file included again, from the worker's
    /// cache or from `reused_unit_map`) starts its top-level `static`
    /// variables again, as a unit php-src compiles or loads anew does (a
    /// function the first run declared keeps its own).
    fn keep_loaded_unit(&mut self, compiled_script: &Arc<CompiledScript>) {
        let unit_address = Arc::as_ptr(compiled_script) as usize;
        if self.loaded_unit_set.insert(unit_address) {
            self.loaded_unit_items.push(compiled_script.clone());
            return;
        }
        self.static_cell_map
            .retain(|(script_key, function_key, _, _), _| {
                *script_key != unit_address || *function_key != u32::MAX
            });
    }

    /// The unit compiled earlier for this file or `eval` place from the
    /// same source (see `reused_unit_map`), its top-level `static`
    /// variables started again (`keep_loaded_unit()`).
    fn find_reusable_unit(
        &mut self,
        unit_path: &Rc<str>,
        source_code: &[u8],
    ) -> Option<Arc<CompiledScript>> {
        let (kept_source, compiled_script) = self.reused_unit_map.get(unit_path)?;
        if **kept_source != *source_code {
            return None;
        }
        let compiled_script = compiled_script.clone();
        self.keep_loaded_unit(&compiled_script);
        Some(compiled_script)
    }

    fn remember_reusable_unit(
        &mut self,
        unit_path: &Rc<str>,
        source_code: &[u8],
        compiled_script: &Arc<CompiledScript>,
    ) {
        self.reused_unit_map.insert(
            unit_path.clone(),
            (Box::from(source_code), compiled_script.clone()),
        );
    }

    /// Starts running a compiled file (or `eval` code) with the current
    /// variables: its compile-time warnings, its functions and classes
    /// first.
    fn enter_compiled_unit(
        &mut self,
        current_frame: &mut CallFrame,
        compiled_script: Arc<CompiledScript>,
        unit_path: Rc<str>,
        include_keyword: &'static str,
        result_slot: u32,
        line_number: u32,
    ) -> Result<InstructionFlow, RaisedError> {
        // Compile-time warnings are shown for the included file.
        let includer_path = std::mem::replace(&mut self.active_unit_path, unit_path.clone());
        for compile_diagnostic in &compiled_script.compile_diagnostic_items {
            let diagnostic_level = if compile_diagnostic.is_deprecation {
                DiagnosticLevel::Deprecated
            } else {
                DiagnosticLevel::Warning
            };
            let report_result = self.report_runtime_error(
                get_level_bit(diagnostic_level),
                &compile_diagnostic.diagnostic_message,
                compile_diagnostic.line_number,
                Some(current_frame),
            );
            if let Err(raised_error) = report_result {
                self.active_unit_path = includer_path;
                return Err(raised_error);
            }
        }
        self.active_unit_path = includer_path;
        let unit_function_handle =
            FunctionHandle::create_handle(compiled_script.clone(), None, unit_path.clone());
        for function_index in &compiled_script.early_function_items {
            let function_handle = unit_function_handle.create_sibling(Some(*function_index));
            let function_name = function_handle.get_function().function_name.clone();
            let lower_name = function_name.to_ascii_lowercase();
            if let Some(existing_handle) = self.function_map.get(&lower_name) {
                let error_message = format!(
                    "Cannot redeclare function {}() (previously declared in {}:{})",
                    String::from_utf8_lossy(&function_name),
                    existing_handle.unit_path,
                    existing_handle.get_function().declared_line
                );
                let declared_line = function_handle.get_function().declared_line;
                let trace_text = self.format_trace_text(None, current_frame);
                return Ok(InstructionFlow::Stop(RunStop::Fatal(
                    error_message,
                    declared_line,
                    trace_text,
                    unit_path,
                )));
            }
            self.function_map.insert(lower_name, function_handle);
        }
        self.declare_early_class_items(&compiled_script, &unit_path)?;
        let mut include_frame = self.create_frame(
            unit_function_handle,
            Some(result_slot),
            current_frame.function_handle.unit_path.clone(),
            line_number,
            Vec::new(),
        );
        // The included code uses the includer's variables: they move to
        // the new frame while it runs, and each of the unit's variable
        // slots is linked to the includer's variable of the same name.
        let mut slot_translation = Vec::new();
        for variable_name in include_frame
            .function_handle
            .get_function()
            .variable_name_items
            .iter()
        {
            slot_translation.push(current_frame.find_or_add_variable(variable_name) as u32);
        }
        include_frame.variable_slot_items = std::mem::take(&mut current_frame.variable_slot_items);
        include_frame.slot_name_items = current_frame.slot_name_items.take();
        include_frame.slot_translation = Some(slot_translation);
        include_frame.is_global_scope = current_frame.is_global_scope;
        include_frame.this_object = current_frame.this_object.clone();
        include_frame.scope_class = current_frame.scope_class.clone();
        include_frame.static_class = current_frame.static_class.clone();
        include_frame.static_scope_id = current_frame.static_scope_id;
        include_frame.hook_property_name = current_frame.hook_property_name.clone();
        include_frame.closure_label = current_frame.closure_label.clone();
        include_frame.include_label = Some((
            include_keyword,
            PhpValue::String(PhpString::from(unit_path.as_ref())),
        ));
        Ok(InstructionFlow::Enter(include_frame))
    }

    /// The frame of the `auto_prepend_file` file, which runs before the
    /// main script with its global variables (php-src's
    /// `php_execute_script()` runs it as a script of its own, so its
    /// stack traces end in `{main}`); `None` when the setting is empty.
    fn prepare_prepend_frame(
        &mut self,
        main_frame: &mut CallFrame,
    ) -> Result<Option<CallFrame>, RaisedError> {
        let Some(prepend_text) = self
            .ini_store
            .read_value("auto_prepend_file")
            .map(|setting_value| setting_value.convert_to_lossy_text())
            .filter(|prepend_text| !prepend_text.is_empty())
        else {
            return Ok(None);
        };
        let fail_prepend = |script_runner: &mut Self| -> RaisedError {
            script_runner.write_error_report(crate::error_output::ErrorReport {
                level_label: "Warning",
                error_message: "Unknown: Failed to open stream: No such file or directory",
                script_path: "Unknown",
                line_number: 0,
                trace_text: None,
            });
            RaisedError::from_stop(RunStop::Fatal(
                format!(
                    "Failed opening required '{prepend_text}' (include_path='{}')",
                    script_runner.get_include_path()
                ),
                0,
                "#0 {main}".to_string(),
                Rc::from("Unknown"),
            ))
        };
        let Some(full_path) = resolve_include_path(
            self.file_access.as_ref(),
            &prepend_text,
            &main_frame.function_handle.unit_path,
            self.get_include_path(),
        ) else {
            return Err(fail_prepend(self));
        };
        let Ok(source_code) = self.file_access.read_file_bytes(&full_path) else {
            return Err(fail_prepend(self));
        };
        if self.included_path_set.insert(full_path.clone()) {
            self.included_path_items.push(full_path.clone());
        }
        let unit_path: Rc<str> = Rc::from(full_path.to_string_lossy().as_ref());
        let saved_path = std::mem::replace(&mut self.active_unit_path, unit_path.clone());
        let enter_result = self.compile_included_source(
            main_frame,
            "require",
            unit_path,
            &source_code,
            0,
            0,
            None,
        );
        self.active_unit_path = saved_path;
        match enter_result? {
            InstructionFlow::Enter(prepend_frame) => {
                let mut prepend_frame = *prepend_frame;
                prepend_frame.include_label = None;
                prepend_frame.return_slot = None;
                Ok(Some(prepend_frame))
            }
            InstructionFlow::Stop(run_stop) => Err(RaisedError::from_stop(run_stop)),
            _ => Ok(None),
        }
    }

    /// A function by name: one declared in PHP, or a built-in one.
    fn find_call_target(&self, function_name: &[u8]) -> Option<CallTarget> {
        // Most calls already name the function in lowercase: no copy then.
        let lower_name: std::borrow::Cow<'_, [u8]> =
            if function_name.iter().any(u8::is_ascii_uppercase) {
                std::borrow::Cow::Owned(function_name.to_ascii_lowercase())
            } else {
                std::borrow::Cow::Borrowed(function_name)
            };
        if let Some(function_handle) = self.function_map.get(lower_name.as_ref()) {
            return Some(CallTarget::User(function_handle.clone()));
        }
        find_builtin_function(&lower_name).map(CallTarget::Builtin)
    }

    /// A constant by its full name: one declared with `const`, or a
    /// built-in one (built-ins are all global).
    fn find_constant(&self, constant_name: &[u8]) -> Option<PhpValue> {
        if let Some(constant_value) = self
            .constant_map
            .get(&normalize_constant_name(constant_name))
        {
            return Some(constant_value.clone());
        }
        find_builtin_constant(constant_name)
    }

    /// "Constant X is deprecated since ..." for a `#[\Deprecated]`
    /// constant just read.
    fn report_constant_deprecation(
        &mut self,
        compiled_function: &CompiledFunction,
        name_index: u32,
        fallback_index: Option<u32>,
    ) {
        // A built-in function's default value (`date_sunrise()`'s
        // `$returnFormat = SUNFUNCS_RET_STRING`) is PHP's own C value,
        // which reads no constant.
        if compiled_function.is_internal {
            return;
        }
        let constant_name = read_constant_name(compiled_function, name_index);
        let found_name = if self
            .constant_map
            .contains_key(&normalize_constant_name(constant_name))
        {
            constant_name
        } else {
            match fallback_index {
                Some(fallback_index) => read_constant_name(compiled_function, fallback_index),
                None => constant_name,
            }
        };
        let Some((deprecation_note, is_internal)) = self
            .deprecated_constant_map
            .get(&normalize_constant_name(found_name))
            .cloned()
        else {
            return;
        };
        self.diagnostic_items.push(RuntimeDiagnostic {
            diagnostic_level: if is_internal {
                DiagnosticLevel::Deprecated
            } else {
                DiagnosticLevel::UserDeprecated
            },
            diagnostic_message: format!(
                "Constant {} is deprecated{}",
                String::from_utf8_lossy(found_name),
                format_deprecation_suffix(&deprecation_note)
            ),
        });
    }

    /// The path a compiled unit was loaded from (`__FILE__`).
    fn get_unit_path<'handle>(&self, function_handle: &'handle FunctionHandle) -> &'handle str {
        &function_handle.unit_path
    }

    /// "Undefined variable $a" for `$a[...] op= ...` and `$a[...]++` when
    /// `$a` is unset (a plain assignment creates it silently).
    fn warn_undefined_root(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &CallFrame,
        element_path: &ElementPath,
    ) {
        let PathRoot::Variable(variable_slot) = element_path.path_root else {
            return;
        };
        if current_frame.get_slot(variable_slot).is_none() {
            let variable_name = String::from_utf8_lossy(
                &compiled_function.variable_name_items[variable_slot as usize],
            );
            self.diagnostic_items
                .push(RuntimeDiagnostic::create_warning(format!(
                    "Undefined variable ${variable_name}"
                )));
        }
    }

    /// The keys of an element path, read from their operands.
    fn read_path_key_items(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &CallFrame,
        element_path: &ElementPath,
    ) -> Vec<PathKey> {
        element_path
            .dimension_items
            .iter()
            .map(|dimension_key| match dimension_key {
                DimensionKey::Append => PathKey::Append,
                DimensionKey::Key(key_operand) => {
                    PathKey::Key(self.read_operand(compiled_function, current_frame, *key_operand))
                }
            })
            .collect()
    }

    /// Reads `$a[k1][k2]` as an expression would.
    fn read_path_value(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        element_path: &ElementPath,
        line_number: u32,
    ) -> Result<PhpValue, RaisedError> {
        if element_path
            .dimension_items
            .iter()
            .any(|dimension_key| matches!(dimension_key, DimensionKey::Append))
        {
            return Err(RaisedError {
                thrown_error: ThrownError::create_error("Error", "Cannot use [] for reading"),
                is_fatal_error: true,
                builtin_trace_entry: None,
                stop_reason: None,
                thrown_object: None,
            });
        }
        let path_key_items =
            self.read_path_key_items(compiled_function, current_frame, element_path);
        let mut current_value =
            self.read_path_root(compiled_function, current_frame, element_path, line_number)?;
        for path_key in &path_key_items {
            let PathKey::Key(key_value) = path_key else {
                return Err(ThrownError::create_error("Error", "Cannot use [] for reading").into());
            };
            current_value = match current_value.resolve_reference() {
                PhpValue::Object(object_handle) => self.fetch_object_dimension(
                    current_frame,
                    &object_handle,
                    key_value,
                    FetchMode::Read,
                    line_number,
                )?,
                _ => fetch_dimension(
                    &current_value,
                    key_value,
                    FetchMode::Read,
                    &mut self.diagnostic_items,
                )?,
            };
        }
        Ok(current_value)
    }

    /// The reference the call that just returned into `return_slot` (or,
    /// with `None`, the call the engine just made) gave back, if it
    /// returned one.
    fn take_returned_reference(&mut self, return_slot: Option<u32>) -> Option<PhpReference> {
        let returned_reference = self.returned_reference.take()?;
        let is_match = returned_reference.return_slot == return_slot
            && (return_slot.is_none()
                || returned_reference.frame_depth == self.frame_items.len() + 1);
        is_match.then_some(returned_reference.reference_cell)
    }

    /// The reference cell of a source, making the variable or element a
    /// reference first if needed.
    fn take_reference(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        reference_source: &ReferenceSource,
        line_number: u32,
    ) -> Result<PhpReference, RaisedError> {
        Ok(match reference_source {
            ReferenceSource::Variable(variable_slot) => {
                make_slot_reference(current_frame, *variable_slot)
            }
            ReferenceSource::Temporary(temporary_slot) => {
                match std::mem::take(
                    &mut current_frame.temporary_slot_items[*temporary_slot as usize],
                ) {
                    PhpValue::Reference(php_reference) => php_reference,
                    plain_value => PhpReference::create_reference(plain_value),
                }
            }
            ReferenceSource::CallResult(result_slot) => {
                let plain_value =
                    std::mem::take(&mut current_frame.temporary_slot_items[*result_slot as usize]);
                match self.take_returned_reference(Some(*result_slot)) {
                    Some(reference_cell) => reference_cell,
                    None => {
                        self.diagnostic_items.push(RuntimeDiagnostic::create_notice(
                            "Only variables should be assigned by reference".to_string(),
                        ));
                        PhpReference::create_reference(plain_value)
                    }
                }
            }
            ReferenceSource::Path(element_path) => {
                let path_key_items =
                    self.read_path_key_items(compiled_function, current_frame, element_path);
                let resolved_root = self.resolve_path_root(
                    compiled_function,
                    current_frame,
                    element_path,
                    RootPurpose::Modify,
                    line_number,
                )?;
                if element_path.dimension_items.is_empty() {
                    return Ok(self.take_root_reference(resolved_root));
                }
                self.apply_path_action(
                    current_frame,
                    resolved_root,
                    &path_key_items,
                    true,
                    ObjectPathMode::Indirect,
                    line_number,
                    &mut take_element_reference,
                )?
            }
        })
    }

    /// Binds a variable or element to a reference cell (`target = &...`).
    fn bind_reference(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        store_target: &StoreTarget,
        php_reference: PhpReference,
        line_number: u32,
    ) -> Result<(), RaisedError> {
        match store_target {
            StoreTarget::Variable(variable_slot) => {
                *current_frame.get_slot_mut(*variable_slot) =
                    Some(PhpValue::Reference(php_reference));
            }
            StoreTarget::Path(element_path) => {
                let path_key_items =
                    self.read_path_key_items(compiled_function, current_frame, element_path);
                let resolved_root = self.resolve_path_root(
                    compiled_function,
                    current_frame,
                    element_path,
                    RootPurpose::BindReference,
                    line_number,
                )?;
                if element_path.dimension_items.is_empty() {
                    self.bind_root_reference(resolved_root, php_reference);
                    return Ok(());
                }
                self.apply_path_action(
                    current_frame,
                    resolved_root,
                    &path_key_items,
                    true,
                    ObjectPathMode::BindReference,
                    line_number,
                    &mut |path_element, _| match path_element {
                        PathElement::Value { element_value, .. } => {
                            *element_value = PhpValue::Reference(php_reference.clone());
                            Ok(())
                        }
                        PathElement::StringOffset { .. } => Err(ThrownError::create_error(
                            "Error",
                            "Cannot create references to/from string offsets",
                        )),
                    },
                )?;
            }
        }
        Ok(())
    }

    /// Adds an element to the array literal being built in a temporary.
    fn add_array_element(
        &mut self,
        current_frame: &mut CallFrame,
        array_slot: u32,
        key_value: Option<PhpValue>,
        element_value: PhpValue,
    ) -> Result<(), RaisedError> {
        let PhpValue::Array(mut array_value) =
            std::mem::take(&mut current_frame.temporary_slot_items[array_slot as usize])
        else {
            unreachable!("InitArray put an array here");
        };
        let add_result = match key_value {
            Some(key_value) => {
                match convert_to_array_key(&key_value, "array", &mut self.diagnostic_items) {
                    Ok(array_key) => {
                        array_value.set_value(array_key, element_value);
                        Ok(())
                    }
                    Err(thrown_error) => Err(thrown_error),
                }
            }
            None => array_value
                .push_value(element_value)
                .map(|_| ())
                .map_err(|_| {
                    ThrownError::create_error(
                        "Error",
                        "Cannot add element to the array as the next element is already occupied",
                    )
                }),
        };
        current_frame.temporary_slot_items[array_slot as usize] = PhpValue::Array(array_value);
        Ok(add_result?)
    }

    /// The warning for `foreach` over something that isn't an array
    /// ("..., true given", "..., int given").
    fn report_foreach_type(&mut self, subject_value: &PhpValue) -> Result<(), RaisedError> {
        let type_word = match subject_value {
            PhpValue::Object(_) => {
                return Err(RaisedError::from_stop(RunStop::Unsupported(format!(
                    "nphp: not supported yet: foreach by reference over an object in {}",
                    self.active_unit_path
                ))));
            }
            PhpValue::Bool(true) => "true".to_string(),
            PhpValue::Bool(false) => "false".to_string(),
            other_value => other_value.get_type_name(),
        };
        self.diagnostic_items
            .push(RuntimeDiagnostic::create_warning(format!(
                "foreach() argument must be of type array|object, {type_word} given"
            )));
        Ok(())
    }

    /// Runs a built-in function. Returns `None` when the output is gone.
    fn call_builtin_function(
        &mut self,
        builtin_function: BuiltinFunction,
        pending_call: &PendingCall,
        call_line: u32,
        caller_frame: Option<&mut CallFrame>,
    ) -> Result<Option<PhpValue>, RaisedError> {
        if matches!(
            builtin_function,
            BuiltinFunction::GeneratorCurrent
                | BuiltinFunction::GeneratorKey
                | BuiltinFunction::GeneratorNext
                | BuiltinFunction::GeneratorValid
                | BuiltinFunction::GeneratorRewind
                | BuiltinFunction::GeneratorSend
                | BuiltinFunction::GeneratorThrow
                | BuiltinFunction::GeneratorGetReturn
        ) {
            let generator_object = pending_call
                .method_context
                .as_ref()
                .and_then(|method_context| method_context.this_object.clone())
                .expect("a generator method runs on a generator");
            let argument_items: Vec<PhpValue> = pending_call
                .positional_items
                .iter()
                .map(PhpValue::resolve_reference)
                .collect();
            let method_name = match builtin_function {
                BuiltinFunction::GeneratorCurrent => "current",
                BuiltinFunction::GeneratorKey => "key",
                BuiltinFunction::GeneratorNext => "next",
                BuiltinFunction::GeneratorValid => "valid",
                BuiltinFunction::GeneratorRewind => "rewind",
                BuiltinFunction::GeneratorSend => "send",
                BuiltinFunction::GeneratorThrow => "throw",
                _ => "getReturn",
            };
            // The stack trace entry is made only if the generator's body
            // runs (most calls of `valid()` or `current()` don't).
            let resume_entry = generator_operation::GeneratorMethodCall {
                file_path: self.active_unit_path.clone(),
                line_number: call_line,
                method_name,
                argument_items: argument_items.clone(),
            };
            let saved_entry = self.generator_resume_entry.replace(resume_entry);
            let method_result = self.run_generator_method(
                builtin_function,
                &generator_object,
                argument_items,
                caller_frame,
                call_line,
            );
            self.generator_resume_entry = saved_entry;
            return Ok(Some(method_result?));
        }
        if fiber_operation::is_fiber_function(builtin_function) {
            return Ok(Some(self.call_fiber_method(
                builtin_function,
                pending_call,
                caller_frame,
                call_line,
            )?));
        }
        if introspection_function::is_introspection_function(builtin_function) {
            return Ok(Some(self.call_introspection_function(
                builtin_function,
                pending_call,
                caller_frame,
                call_line,
            )?));
        }
        if engine_function::is_engine_function(builtin_function) {
            return Ok(Some(self.call_engine_function(
                builtin_function,
                pending_call,
                caller_frame,
                call_line,
            )?));
        }
        let make_trace_entry = |runner: &Self| {
            let mut trace_entry = TraceEntry::create_builtin(
                runner.active_unit_path.clone(),
                call_line,
                &String::from_utf8_lossy(pending_call.display_name.get_byte_slice()),
                pending_call
                    .positional_items
                    .iter()
                    .map(|argument_value| TraceArgument::create_positional(argument_value.clone()))
                    .collect(),
            );
            if let Some(method_context) = &pending_call.method_context
                && method_context.this_object.is_some()
            {
                trace_entry.call_type = Some("->");
            }
            trace_entry
        };
        let is_enum_builtin = matches!(
            builtin_function,
            BuiltinFunction::EnumCases
                | BuiltinFunction::EnumFrom
                | BuiltinFunction::EnumTryFrom
                | BuiltinFunction::ThrowableConstruct
                | BuiltinFunction::ErrorExceptionConstruct
        );
        if let Some((argument_name, _)) = pending_call.named_items.first()
            && !is_enum_builtin
        {
            return Err(RaisedError {
                is_fatal_error: false,
                thrown_error: ThrownError::create_error(
                    "Error",
                    format!(
                        "Unknown named parameter ${}",
                        String::from_utf8_lossy(argument_name)
                    ),
                ),
                builtin_trace_entry: Some(Box::new(make_trace_entry(self))),
                stop_reason: None,
                thrown_object: None,
            });
        }
        match builtin_function {
            BuiltinFunction::ClosureBind | BuiltinFunction::ClosureBindTo => {
                let mut argument_items: Vec<PhpValue> = pending_call
                    .positional_items
                    .iter()
                    .map(PhpValue::resolve_reference)
                    .collect();
                if builtin_function == BuiltinFunction::ClosureBindTo {
                    let closure_object = pending_call
                        .method_context
                        .as_ref()
                        .and_then(|method_context| method_context.this_object.clone())
                        .expect("bindTo() runs on a closure");
                    argument_items.insert(0, PhpValue::Object(closure_object));
                }
                let PhpValue::Object(closure_object) =
                    argument_items.first().cloned().unwrap_or_default()
                else {
                    return Err(RaisedError {
                        is_fatal_error: false,
                        thrown_error: ThrownError::create_error(
                            "ArgumentCountError",
                            "Closure::bind() expects at least 2 arguments",
                        ),
                        builtin_trace_entry: Some(Box::new(make_trace_entry(self))),
                        stop_reason: None,
                        thrown_object: None,
                    });
                };
                let new_this = match argument_items.get(1) {
                    Some(PhpValue::Object(new_this)) => Some(new_this.clone()),
                    _ => None,
                };
                Ok(Some(self.bind_closure(
                    caller_frame,
                    &closure_object,
                    new_this,
                    argument_items.get(2),
                )?))
            }
            BuiltinFunction::ClosureCall
            | BuiltinFunction::ClosureInvoke
            | BuiltinFunction::ClosureFromCallable => {
                unreachable!("handled when the call is made")
            }
            BuiltinFunction::EnumCases
            | BuiltinFunction::EnumFrom
            | BuiltinFunction::EnumTryFrom => {
                let trace_entry = make_trace_entry(self);
                Ok(Some(self.call_enum_builtin(
                    builtin_function,
                    pending_call,
                    trace_entry,
                    caller_frame,
                    call_line,
                )?))
            }
            BuiltinFunction::ThrowableConstruct
            | BuiltinFunction::ThrowableGetMessage
            | BuiltinFunction::ThrowableGetCode
            | BuiltinFunction::ThrowableGetPrevious
            | BuiltinFunction::ThrowableGetFile
            | BuiltinFunction::ThrowableGetLine
            | BuiltinFunction::ThrowableGetTrace
            | BuiltinFunction::ThrowableGetTraceAsString
            | BuiltinFunction::ThrowableToString
            | BuiltinFunction::ThrowableClone
            | BuiltinFunction::ThrowableWakeup
            | BuiltinFunction::ErrorExceptionConstruct
            | BuiltinFunction::ErrorExceptionGetSeverity => {
                let trace_entry = make_trace_entry(self);
                Ok(Some(self.call_throwable_builtin(
                    builtin_function,
                    pending_call,
                    trace_entry,
                )?))
            }
            BuiltinFunction::VarDump => {
                if pending_call.positional_items.is_empty() {
                    return Err(RaisedError {
                        is_fatal_error: false,
                        thrown_error: ThrownError::create_error(
                            "ArgumentCountError",
                            "var_dump() expects at least 1 argument, 0 given",
                        ),
                        builtin_trace_entry: Some(Box::new(make_trace_entry(self))),
                        stop_reason: None,
                        thrown_object: None,
                    });
                }
                let runtime_setting = self.runtime_setting;
                // `__debugInfo()` runs PHP code while the value is printed:
                // the runner and the caller's frame are shared through
                // cells, and the first error stops the dump.
                let runner_cell = std::cell::RefCell::new(&mut *self);
                let frame_cell = std::cell::RefCell::new(caller_frame);
                let error_cell: std::cell::RefCell<Option<RaisedError>> =
                    std::cell::RefCell::new(None);
                let mut dump_items = Vec::new();
                for argument_value in &pending_call.positional_items {
                    let dump_bytes = format_var_dump(
                        argument_value,
                        &runtime_setting,
                        &|object_handle| {
                            if error_cell.borrow().is_some() {
                                return Some(PhpArray::create_empty());
                            }
                            let mut runner = runner_cell.borrow_mut();
                            let mut caller_frame = frame_cell.borrow_mut();
                            match runner.describe_dumped_object(
                                object_handle,
                                caller_frame.as_deref_mut(),
                                call_line,
                            ) {
                                Ok(described_array) => described_array,
                                Err(raised_error) => {
                                    *error_cell.borrow_mut() = Some(raised_error);
                                    Some(PhpArray::create_empty())
                                }
                            }
                        },
                        &|object_handle, table_key| {
                            runner_cell
                                .borrow()
                                .describe_property_type(object_handle, table_key)
                        },
                    );
                    if error_cell.borrow().is_some() {
                        break;
                    }
                    dump_items.push(dump_bytes);
                }
                if let Some(raised_error) = error_cell.into_inner() {
                    return Err(raised_error);
                }
                for dump_bytes in dump_items {
                    if !self.write_output_bytes(&dump_bytes) {
                        return Ok(None);
                    }
                }
                Ok(Some(PhpValue::Null))
            }
            BuiltinFunction::Count => {
                let argument_count = pending_call.positional_items.len();
                if !(1..=2).contains(&argument_count) {
                    let expected_text = if argument_count == 0 {
                        "at least 1 argument"
                    } else {
                        "at most 2 arguments"
                    };
                    return Err(RaisedError {
                        is_fatal_error: false,
                        thrown_error: ThrownError::create_error(
                            "ArgumentCountError",
                            format!("count() expects {expected_text}, {argument_count} given"),
                        ),
                        builtin_trace_entry: Some(Box::new(make_trace_entry(self))),
                        stop_reason: None,
                        thrown_object: None,
                    });
                }
                let is_recursive = pending_call
                    .positional_items
                    .get(1)
                    .is_some_and(|mode_value| {
                        matches!(mode_value.resolve_reference(), PhpValue::Int(1))
                    });
                if let PhpValue::Object(object_handle) =
                    pending_call.positional_items[0].resolve_reference()
                    && let Some(element_count) =
                        self.count_countable_object(caller_frame, &object_handle, call_line)?
                {
                    return Ok(Some(PhpValue::Int(element_count)));
                }
                match count_array_elements(
                    &pending_call.positional_items[0],
                    is_recursive,
                    &mut self.diagnostic_items,
                ) {
                    Some(element_count) => Ok(Some(PhpValue::Int(element_count))),
                    None => Err(RaisedError {
                        is_fatal_error: false,
                        thrown_error: ThrownError::create_error(
                            "TypeError",
                            format!(
                                "count(): Argument #1 ($value) must be of type Countable|array, {} given",
                                pending_call.positional_items[0].get_type_name()
                            ),
                        ),
                        // PHP compiles count() to its own instruction, so
                        // this error has no call line in the trace.
                        builtin_trace_entry: None,
                        stop_reason: None,
                        thrown_object: None,
                    }),
                }
            }
            _ => unreachable!("engine functions are dispatched first"),
        }
    }

    /// The parameter an argument being sent goes to, with its position:
    /// by name, or the next position.
    fn find_send_parameter<'frame>(
        &self,
        compiled_function: &CompiledFunction,
        current_frame: &'frame CallFrame,
        name_index: Option<u32>,
    ) -> Option<(usize, &'frame ParameterInfo)> {
        let pending_call = current_frame.pending_call_items.last()?;
        if pending_call.magic_name.is_some() {
            return None;
        }
        let CallTarget::User(function_handle) = &pending_call.call_target else {
            return None;
        };
        let parameter_items = &function_handle.get_function().parameter_items;
        match name_index {
            Some(name_index) => {
                let argument_name = read_constant_name(compiled_function, name_index);
                parameter_items
                    .iter()
                    .enumerate()
                    .find(|(_, parameter_info)| *parameter_info.parameter_name == *argument_name)
            }
            None => {
                let argument_position = pending_call.positional_items.len();
                match parameter_items.get(argument_position) {
                    Some(parameter_info) => Some((argument_position, parameter_info)),
                    None => parameter_items
                        .last()
                        .filter(|parameter_info| parameter_info.is_variadic)
                        .map(|parameter_info| (argument_position, parameter_info)),
                }
            }
        }
    }

    fn push_argument_value(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        name_index: Option<u32>,
        php_value: PhpValue,
    ) -> Result<(), RaisedError> {
        let pending_call = current_frame
            .pending_call_items
            .last_mut()
            .expect("a call is pending");
        match name_index {
            Some(name_index) => {
                let argument_name = read_constant_name(compiled_function, name_index);
                if pending_call
                    .named_items
                    .iter()
                    .any(|(existing_name, _)| **existing_name == *argument_name)
                {
                    return Err(ThrownError::create_error(
                        "Error",
                        format!(
                            "Named parameter ${} overwrites previous argument",
                            String::from_utf8_lossy(argument_name)
                        ),
                    )
                    .into());
                }
                pending_call
                    .named_items
                    .push((argument_name.into(), php_value));
            }
            None => pending_call.positional_items.push(php_value),
        }
        Ok(())
    }

    /// One argument of `f(...$traversable)`: a string key is a named
    /// argument, an int key the next positional one. A by-reference
    /// parameter gets the value, with PHP's warning.
    fn send_traversable_argument(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        key_value: PhpValue,
        element_value: PhpValue,
        call_line: u32,
    ) -> Result<(), RaisedError> {
        let pending_call = current_frame
            .pending_call_items
            .last()
            .expect("a call is pending");
        match key_value {
            PhpValue::String(string_key) => {
                current_frame
                    .pending_call_items
                    .last_mut()
                    .expect("a call is pending")
                    .named_items
                    .push((string_key.get_byte_slice().into(), element_value));
            }
            PhpValue::Int(_) => {
                if !pending_call.named_items.is_empty() {
                    return Err(ThrownError::create_error(
                        "Error",
                        "Cannot use positional argument after named argument during unpacking",
                    )
                    .into());
                }
                let argument_number = pending_call.positional_items.len() + 1;
                let target_name = self.get_target_name(pending_call);
                if self
                    .find_send_parameter(compiled_function, current_frame, None)
                    .is_some_and(|(_, parameter_info)| parameter_info.is_by_reference)
                {
                    self.diagnostic_items.push(RuntimeDiagnostic::create_warning(format!(
                        "Cannot pass by-reference argument {argument_number} of {target_name}() by unpacking a Traversable, passing by-value instead"
                    )));
                    self.flush_diagnostic_items(call_line, Some(current_frame))?;
                }
                current_frame
                    .pending_call_items
                    .last_mut()
                    .expect("a call is pending")
                    .positional_items
                    .push(element_value);
            }
            _ => {
                return Err(ThrownError::create_error(
                    "Error",
                    "Keys must be of type int|string during argument unpacking",
                )
                .into());
            }
        }
        Ok(())
    }

    fn get_target_name(&self, pending_call: &PendingCall) -> String {
        get_call_label(pending_call)
    }

    fn create_frame(
        &mut self,
        function_handle: FunctionHandle,
        return_slot: Option<u32>,
        call_path: Rc<str>,
        call_line: u32,
        trace_argument_items: Vec<TraceArgument>,
    ) -> Box<CallFrame> {
        let mut call_frame =
            self.create_call_frame(function_handle, return_slot, call_path, call_line);
        if trace_argument_items.capacity() > 0 {
            call_frame.trace_argument_items = trace_argument_items;
        }
        call_frame
    }

    /// The function's [`FunctionCache`]: the one its unit noted, the
    /// request's, or a new one.
    fn find_function_cache(&mut self, function_handle: &FunctionHandle) -> Rc<FunctionCache> {
        if let Some(function_cache) = function_handle.find_noted_cache() {
            return function_cache;
        }
        let cache_key = function_handle.get_cache_key();
        let extension_module = self
            .extension_registry
            .stub_module_map
            .get(&cache_key.0)
            .copied();
        let function_cache = self.function_cache_map.find_or_create_cache(cache_key, || {
            let compiled_function = function_handle.get_function();
            FunctionCache {
                constant_value_items: compiled_function
                    .constant_items
                    .iter()
                    .map(convert_constant_value)
                    .collect(),
                release_table: compiled_function.read_release_table(),
                extension_module,
                call_target_items: RefCell::new(Vec::new()),
            }
        });
        function_handle.note_function_cache(&function_cache);
        function_cache
    }

    /// A new frame for a call: a finished one from the pool, filled in,
    /// or a new one.
    fn create_call_frame(
        &mut self,
        function_handle: FunctionHandle,
        return_slot: Option<u32>,
        call_path: Rc<str>,
        call_line: u32,
    ) -> Box<CallFrame> {
        let function_cache = self.find_function_cache(&function_handle);
        let silence_base = self.engine_state.silence_stack.len();
        let compiled_function = function_handle.get_function();
        let variable_count = compiled_function.variable_name_items.len();
        let temporary_count = compiled_function.temporary_count as usize;
        let parameter_count = compiled_function.parameter_items.len();
        let iterator_count = compiled_function.iterator_count as usize;
        let Some(mut call_frame) = self.frame_pool.take_frame() else {
            return Box::new(CallFrame {
                instruction_index: 0,
                variable_slot_items: vec![None; variable_count],
                slot_name_items: None,
                slot_translation: None,
                is_global_scope: false,
                call_path,
                include_label: None,
                temporary_slot_items: vec![PhpValue::Null; temporary_count],
                function_cache,
                pending_call_items: Vec::new(),
                constructing_slot_items: Vec::new(),
                is_constructor_frame: false,
                iterator_items: (0..iterator_count).map(|_| None).collect(),
                return_slot,
                call_line,
                passed_parameter_items: vec![false; parameter_count],
                trace_argument_items: Vec::new(),
                function_handle,
                this_object: None,
                scope_class: None,
                static_class: None,
                is_call_boundary: false,
                static_scope_id: u32::MAX,
                hook_property_name: None,
                closure_label: None,
                caught_exception: None,
                pending_action_items: Vec::new(),
                silence_base,
                resume_trace_entry: None,
            });
        };
        // A pooled frame holds only unset variables and null temporaries,
        // and none of the values of its last call (see
        // `FramePool::recycle_frame`).
        call_frame.variable_slot_items.truncate(variable_count);
        call_frame.variable_slot_items.resize(variable_count, None);
        call_frame.temporary_slot_items.truncate(temporary_count);
        call_frame
            .temporary_slot_items
            .resize(temporary_count, PhpValue::Null);
        call_frame
            .passed_parameter_items
            .resize(parameter_count, false);
        call_frame
            .iterator_items
            .resize_with(iterator_count, || None);
        call_frame.function_handle = function_handle;
        call_frame.instruction_index = 0;
        call_frame.is_global_scope = false;
        call_frame.call_path = call_path;
        call_frame.function_cache = function_cache;
        call_frame.is_constructor_frame = false;
        call_frame.return_slot = return_slot;
        call_frame.call_line = call_line;
        call_frame.is_call_boundary = false;
        call_frame.static_scope_id = u32::MAX;
        call_frame.silence_base = silence_base;
        call_frame
    }

    /// An empty frame that stands in for the running frame while a nested
    /// call runs (see [`Self::run_nested_call`]).
    /// A placeholder of a frame that keeps its class scope and `$this`,
    /// to resolve a callable as that code would (`[$this, 'privateMethod']`
    /// given to `call_user_func()` or `array_map()`).
    fn create_scope_frame(&self, running_frame: &CallFrame) -> CallFrame {
        let mut scope_frame = self.create_placeholder_frame(running_frame);
        scope_frame.scope_class = running_frame.scope_class.clone();
        scope_frame.static_class = running_frame.static_class.clone();
        scope_frame.this_object = running_frame.this_object.clone();
        scope_frame
    }

    fn create_placeholder_frame(&self, running_frame: &CallFrame) -> CallFrame {
        CallFrame {
            function_handle: running_frame.function_handle.clone(),
            instruction_index: running_frame.instruction_index,
            variable_slot_items: Vec::new(),
            slot_name_items: None,
            slot_translation: None,
            is_global_scope: false,
            call_path: running_frame.call_path.clone(),
            include_label: None,
            temporary_slot_items: Vec::new(),
            function_cache: running_frame.function_cache.clone(),
            pending_call_items: Vec::new(),
            constructing_slot_items: Vec::new(),
            is_constructor_frame: false,
            iterator_items: Vec::new(),
            return_slot: None,
            call_line: running_frame.call_line,
            passed_parameter_items: Vec::new(),
            trace_argument_items: Vec::new(),
            this_object: None,
            scope_class: None,
            static_class: None,
            is_call_boundary: false,
            static_scope_id: u32::MAX,
            hook_property_name: None,
            closure_label: None,
            caught_exception: None,
            pending_action_items: Vec::new(),
            silence_base: self.engine_state.silence_stack.len(),
            resume_trace_entry: None,
        }
    }

    /// Like [`Self::read_operand`], but a temporary is moved out: its
    /// value is used once, and objects in it must not stay alive (their
    /// destructor runs when the last handle goes).
    fn take_operand(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &mut CallFrame,
        operand: Operand,
    ) -> PhpValue {
        match operand {
            Operand::Temporary(temporary_slot) => {
                std::mem::take(&mut current_frame.temporary_slot_items[temporary_slot as usize])
            }
            other_operand => self.read_operand(compiled_function, current_frame, other_operand),
        }
    }

    /// The reference cell of the global variable `variable_name`, created
    /// (as null) if needed. The top-level frame is the bottom of the stack.
    fn find_global_cell(&mut self, variable_name: &[u8]) -> PhpReference {
        // The frame that holds the global variables now: the main script,
        // or a file it included that is running (it holds them while it
        // runs).
        let global_frame = self
            .frame_items
            .iter_mut()
            .rev()
            .find(|call_frame| call_frame.is_global_scope)
            .expect("the main script's frame is at the bottom of the stack");
        // The global variables only grow (an unset one keeps its slot), so
        // a name keeps its slot: the slot noted the last time is used when
        // it still has that name, instead of searching the names.
        let noted_index = self
            .global_slot_map
            .get(variable_name)
            .copied()
            .filter(|noted_index| {
                global_frame
                    .get_slot_name_items()
                    .get(*noted_index)
                    .is_some_and(|slot_name| **slot_name == *variable_name)
            });
        let slot_index = match noted_index {
            Some(noted_index) => noted_index,
            None => {
                let slot_index = global_frame.find_or_add_variable(variable_name);
                self.global_slot_map
                    .insert(variable_name.to_vec(), slot_index);
                slot_index
            }
        };
        make_index_reference(global_frame, slot_index)
    }

    /// The value of an operand; an unset variable warns and reads as null.
    fn read_operand(
        &mut self,
        compiled_function: &CompiledFunction,
        current_frame: &CallFrame,
        operand: Operand,
    ) -> PhpValue {
        match operand {
            Operand::Variable(variable_slot) => match current_frame.get_slot(variable_slot) {
                Some(php_value) => php_value.resolve_reference(),
                None => {
                    let variable_name = String::from_utf8_lossy(
                        &compiled_function.variable_name_items[variable_slot as usize],
                    );
                    self.diagnostic_items
                        .push(RuntimeDiagnostic::create_warning(format!(
                            "Undefined variable ${variable_name}"
                        )));
                    PhpValue::Null
                }
            },
            Operand::Temporary(temporary_slot) => {
                current_frame.temporary_slot_items[temporary_slot as usize].clone()
            }
            Operand::Constant(constant_index) => {
                current_frame.function_cache.constant_value_items[constant_index as usize].clone()
            }
        }
    }

    /// The stack trace, from `#0` (the innermost call) to `#n {main}`.
    fn format_trace_text(
        &self,
        builtin_trace_entry: Option<TraceEntry>,
        top_frame: &CallFrame,
    ) -> String {
        self.format_trace_entries(&self.collect_trace_entries(builtin_trace_entry, top_frame))
    }

    /// Arguments as stack traces show them: `1, 'a very long str...',
    /// 1.5, NULL, true, Array`.
    fn format_trace_argument_items(&self, argument_items: &[TraceArgument]) -> String {
        argument_items
            .iter()
            .map(|trace_argument| {
                let name_prefix = match &trace_argument.argument_name {
                    Some(argument_name) => format!("{}: ", String::from_utf8_lossy(argument_name)),
                    None => String::new(),
                };
                name_prefix + &self.format_trace_value(&trace_argument.argument_value)
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn format_trace_value(&self, trace_value: &PhpValue) -> String {
        match trace_value.resolve_reference() {
            PhpValue::Null | PhpValue::Uninitialized => "NULL".to_string(),
            PhpValue::Bool(bool_value) => bool_value.to_string(),
            PhpValue::Int(int_value) => int_value.to_string(),
            PhpValue::Float(float_value) => {
                format_float_with_zero_fraction(float_value, self.runtime_setting.precision)
            }
            PhpValue::String(string_value) => {
                let string_byte_slice = string_value.get_byte_slice();
                if string_byte_slice.len() > 15 {
                    format!("'{}...'", escape_trace_bytes(&string_byte_slice[..15]))
                } else {
                    format!("'{}'", escape_trace_bytes(string_byte_slice))
                }
            }
            PhpValue::Array(_) => "Array".to_string(),
            // An enum case is shown as `Suit::Hearts`.
            PhpValue::Object(object_handle)
                if self.get_object_class(&object_handle).class_flavor
                    == nphp_compiler::bytecode::ClassFlavor::Enum =>
            {
                let case_name = match object_handle.read_property(&PhpString::from("name")) {
                    Some(PhpValue::String(name_string)) => name_string.convert_to_lossy_text(),
                    _ => String::new(),
                };
                format!("{}::{case_name}", object_handle.get_display_class_name())
            }
            PhpValue::Object(object_handle) => {
                format!("Object({})", object_handle.get_display_class_name())
            }
            PhpValue::Resource(resource_handle) => {
                format!("Resource id #{}", resource_handle.get_resource_id())
            }
            PhpValue::Reference(_) => unreachable!("resolved above"),
        }
    }
}

/// A string argument as stack traces show it (php-src's
/// `smart_str_append_escaped()`): control bytes, backslashes and bytes
/// above 126 escaped.
fn escape_trace_bytes(string_bytes: &[u8]) -> String {
    let mut escaped_text = String::with_capacity(string_bytes.len());
    for string_byte in string_bytes {
        match *string_byte {
            b'\n' => escaped_text.push_str("\\n"),
            b'\r' => escaped_text.push_str("\\r"),
            b'\t' => escaped_text.push_str("\\t"),
            0x0C => escaped_text.push_str("\\f"),
            0x0B => escaped_text.push_str("\\v"),
            b'\\' => escaped_text.push_str("\\\\"),
            0x1B => escaped_text.push_str("\\e"),
            plain_byte @ 32..=126 => escaped_text.push(char::from(plain_byte)),
            other_byte => escaped_text.push_str(&format!("\\x{other_byte:02X}")),
        }
    }
    escaped_text
}

/// The reference cell of the element at the end of a path, making the
/// element a reference first if needed.
fn take_element_reference(
    path_element: PathElement<'_>,
    _diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Result<PhpReference, ThrownError> {
    match path_element {
        PathElement::Value { element_value, .. } => Ok(match element_value {
            PhpValue::Reference(php_reference) => php_reference.clone(),
            plain_value => {
                let php_reference = PhpReference::create_reference(std::mem::take(plain_value));
                *plain_value = PhpValue::Reference(php_reference.clone());
                php_reference
            }
        }),
        PathElement::StringOffset { .. } => Err(ThrownError::create_error(
            "Error",
            "Cannot create references to/from string offsets",
        )),
    }
}

/// The name of a call's target in messages: `f`, or `A::f` for a method.
/// `(array) $value`: an object gives its property table (with PHP's
/// mangled keys for protected and private properties), a scalar a
/// one-element list, null an empty array. A closure is wrapped like a
/// scalar, as php-src's `convert_to_array()` does.
fn convert_value_to_array(php_value: &PhpValue) -> PhpArray {
    match php_value.resolve_reference() {
        PhpValue::Array(array_value) => array_value,
        PhpValue::Null | PhpValue::Uninitialized => PhpArray::create_empty(),
        PhpValue::Object(object_handle)
            if object_handle.get_class_name().get_byte_slice() == b"Closure" =>
        {
            PhpArray::create_list(vec![PhpValue::Object(object_handle)])
        }
        PhpValue::Object(object_handle) => {
            let mut property_array = PhpArray::create_empty();
            for (property_key, property_value) in object_handle
                .get_shown_property_table()
                .iterate_entry_items()
            {
                if matches!(property_value, PhpValue::Uninitialized) {
                    continue;
                }
                let array_key = match property_key {
                    ArrayKey::String(key_text) => ArrayKey::create_from_string(key_text),
                    int_key => int_key,
                };
                property_array.set_value(array_key, property_value.clone());
            }
            property_array
        }
        scalar_value => PhpArray::create_list(vec![scalar_value]),
    }
}

/// `(object) $value`: an array's elements become a `stdClass`'s
/// properties; a scalar is its `scalar` property.
fn convert_value_to_object(php_value: &PhpValue) -> ObjectHandle {
    let resolved_value = php_value.resolve_reference();
    if let PhpValue::Object(object_handle) = resolved_value {
        return object_handle;
    }
    let object_handle = ObjectHandle::create_object(PhpString::from("stdClass"), false);
    match resolved_value {
        PhpValue::Null | PhpValue::Uninitialized => {}
        PhpValue::Array(array_value) => {
            for (array_key, element_value) in array_value.iterate_entry_items() {
                let property_name = match array_key {
                    ArrayKey::String(key_text) => key_text,
                    ArrayKey::Int(int_key) => PhpString::from(int_key.to_string()),
                };
                object_handle.write_property(property_name, element_value.clone());
            }
        }
        scalar_value => object_handle.write_property(PhpString::from("scalar"), scalar_value),
    }
    object_handle
}

/// " since 1.0, use new()": the details of a `#[\Deprecated]` notice.
fn format_deprecation_suffix(
    deprecation_note: &nphp_compiler::bytecode::DeprecationNote,
) -> String {
    let mut suffix_text = String::new();
    if let Some(since_text) = &deprecation_note.since_text {
        suffix_text.push_str(&format!(" since {since_text}"));
    }
    if let Some(note_message) = &deprecation_note.note_message {
        suffix_text.push_str(&format!(", {note_message}"));
    }
    suffix_text
}

fn get_call_label(pending_call: &PendingCall) -> String {
    if let Some(function_label) = &pending_call.function_label {
        return function_label.to_string();
    }
    match &pending_call.call_target {
        CallTarget::User(function_handle) => {
            let function_name =
                String::from_utf8_lossy(&function_handle.get_function().function_name).into_owned();
            match &pending_call.method_context {
                Some(method_context) => format!(
                    "{}::{function_name}",
                    method_context.scope_class.get_name_text()
                ),
                None => function_name,
            }
        }
        CallTarget::Builtin(_) | CallTarget::Discard | CallTarget::StoredProperty { .. } => {
            String::from_utf8_lossy(pending_call.display_name.get_byte_slice()).into_owned()
        }
    }
}

/// Assigns to a variable; through the reference if it is bound to one.
fn assign_variable_slot(current_frame: &mut CallFrame, variable_slot: u32, php_value: PhpValue) {
    match current_frame.get_slot(variable_slot) {
        Some(PhpValue::Reference(php_reference)) => php_reference.set_value(php_value),
        _ => *current_frame.get_slot_mut(variable_slot) = Some(php_value),
    }
}

/// `.=` in place: appends `right_text` to the string `target_value` holds
/// (itself or through a reference), copying it only if it is shared, as
/// php-src's `concat_function()` extends its result when it is the left
/// operand. Gives the new value (`Null` unless `is_result_wanted`), or
/// `None`, changing nothing, when the target doesn't hold a string.
fn append_text_in_place(
    target_value: &mut PhpValue,
    right_text: &PhpString,
    is_result_wanted: bool,
) -> Option<PhpValue> {
    let append_string = |target_string: &mut PhpString| {
        target_string.append_byte_slice(right_text.get_byte_slice());
        if is_result_wanted {
            PhpValue::String(target_string.clone())
        } else {
            PhpValue::Null
        }
    };
    match target_value {
        PhpValue::String(target_string) => Some(append_string(target_string)),
        PhpValue::Reference(php_reference) => {
            php_reference.update_value(|referenced_value| match referenced_value {
                PhpValue::String(target_string) => Some(append_string(target_string)),
                _ => None,
            })
        }
        _ => None,
    }
}

/// The reference cell of a variable, turning the variable into a
/// reference first if needed (`f($x)` for `function f(&$p)`).
fn make_slot_reference(current_frame: &mut CallFrame, variable_slot: u32) -> PhpReference {
    let slot_value = current_frame.get_slot_mut(variable_slot);
    if let Some(PhpValue::Reference(php_reference)) = slot_value {
        return php_reference.clone();
    }
    let php_reference = PhpReference::create_reference(slot_value.take().unwrap_or_default());
    *slot_value = Some(PhpValue::Reference(php_reference.clone()));
    php_reference
}

/// The reference cell of the variable at `slot_index` (an index into the
/// frame's variables, not a unit slot), making it a reference if needed.
fn make_index_reference(call_frame: &mut CallFrame, slot_index: usize) -> PhpReference {
    let slot_value = &mut call_frame.variable_slot_items[slot_index];
    if let Some(PhpValue::Reference(php_reference)) = slot_value {
        return php_reference.clone();
    }
    let php_reference = PhpReference::create_reference(slot_value.take().unwrap_or_default());
    *slot_value = Some(PhpValue::Reference(php_reference.clone()));
    php_reference
}

/// An argument as the parameter receives it: a reference for `&$x`,
/// otherwise the value.
/// "strlen() expects exactly 1 argument, 2 given": a built-in function
/// rejects too few arguments and too many (a PHP function ignores extra
/// ones).
fn check_internal_argument_count(
    make_function_label: &dyn Fn() -> String,
    parameter_items: &[ParameterInfo],
    passed_count: usize,
    has_named_argument: bool,
) -> Option<String> {
    let is_variadic = parameter_items
        .last()
        .is_some_and(|parameter_info| parameter_info.is_variadic);
    let required_count = parameter_items
        .iter()
        .filter(|parameter_info| !parameter_info.is_optional && !parameter_info.is_variadic)
        .count();
    let maximum_count = (!is_variadic).then_some(parameter_items.len());
    let (amount_word, expected_count) =
        if maximum_count.is_some_and(|maximum_count| passed_count > maximum_count) {
            let maximum_count = maximum_count.unwrap_or_default();
            (
                if maximum_count == required_count {
                    "exactly"
                } else {
                    "at most"
                },
                maximum_count,
            )
        } else if passed_count < required_count && !has_named_argument {
            (
                if maximum_count == Some(required_count) {
                    "exactly"
                } else {
                    "at least"
                },
                required_count,
            )
        } else {
            return None;
        };
    Some(format!(
        "{}() expects {amount_word} {expected_count} argument{}, {passed_count} given",
        make_function_label(),
        if expected_count == 1 { "" } else { "s" }
    ))
}

fn prepare_parameter_value(parameter_info: &ParameterInfo, argument_value: PhpValue) -> PhpValue {
    if parameter_info.is_by_reference {
        argument_value
    } else {
        argument_value.resolve_reference()
    }
}

/// Like reading the variable, but an unset variable is just null
/// (`isset()`, `??`).
fn read_variable_quietly(current_frame: &CallFrame, variable_slot: u32) -> PhpValue {
    current_frame
        .get_slot(variable_slot)
        .as_ref()
        .map(PhpValue::resolve_reference)
        .unwrap_or_default()
}

fn read_operand_quietly(current_frame: &CallFrame, operand: Operand) -> PhpValue {
    match operand {
        Operand::Variable(variable_slot) => read_variable_quietly(current_frame, variable_slot),
        Operand::Temporary(temporary_slot) => {
            current_frame.temporary_slot_items[temporary_slot as usize].clone()
        }
        Operand::Constant(constant_index) => {
            current_frame.function_cache.constant_value_items[constant_index as usize].clone()
        }
    }
}

/// Empties a built-in function's frame when it returns: its arguments
/// are copies of the caller's values, released without making them
/// possible roots of the cycle collector (php-src frees an internal
/// function's arguments with `zval_ptr_dtor_nogc()`).
fn release_argument_copies(current_frame: &mut CallFrame) {
    for slot_value in current_frame.variable_slot_items.iter_mut() {
        if let Some(argument_value) = slot_value.take() {
            argument_value.drop_engine_copy();
        }
    }
}

/// For each instruction of a function, the temporaries it reads for the
/// last time (see [`CompiledFunction::read_release_table`]).
type ReleaseTable = Arc<[Box<[u32]>]>;

/// A unit compiled for an included file or an `eval` place, with the
/// source it was compiled from (see `ScriptRunner::reused_unit_map`).
type ReusableUnit = (Box<[u8]>, Arc<CompiledScript>);

/// Empties the temporaries the instruction at `instruction_index` read
/// for the last time (php-src frees a `TMP_VAR` when it is used).
#[inline(always)]
fn release_read_temporaries(current_frame: &mut CallFrame, instruction_index: usize) {
    let CallFrame {
        function_cache,
        temporary_slot_items,
        ..
    } = current_frame;
    let Some(release_items) = function_cache.release_table.get(instruction_index) else {
        return;
    };
    for temporary_slot in release_items.iter() {
        if let Some(temporary_value) = temporary_slot_items.get_mut(*temporary_slot as usize) {
            // php-src frees a `TMP_VAR` with `zval_ptr_dtor_nogc()`.
            std::mem::take(temporary_value).drop_engine_copy();
        }
    }
}

/// Whether `ScriptRunner::run_pending_destructors` has work: an object
/// waiting for `__destruct`, or a freed user stream waiting for its
/// wrapper's `stream_close()`.
#[inline]
pub(super) fn has_pending_release_items() -> bool {
    nphp_runtime::php_object::has_pending_destructor_items()
        || nphp_ext_api::php_stream::has_pending_user_closes()
}

/// Whether overwriting this value cannot drop an object, array, string,
/// reference or stream (and therefore cannot queue a destructor or close a
/// stream).
#[inline(always)]
fn is_scalar_without_drop(php_value: &PhpValue) -> bool {
    matches!(
        php_value,
        PhpValue::Null | PhpValue::Bool(_) | PhpValue::Int(_) | PhpValue::Float(_)
    )
}

/// The int an operand holds, or `None` when it holds anything else (or the
/// variable is unset).
#[inline(always)]
fn read_fast_int(
    operand_value: Operand,
    variable_items: &[Option<PhpValue>],
    temporary_items: &[PhpValue],
    constant_items: &[PhpValue],
) -> Option<i64> {
    match operand_value {
        Operand::Variable(variable_slot) => match variable_items.get(variable_slot as usize) {
            Some(Some(PhpValue::Int(int_value))) => Some(*int_value),
            _ => None,
        },
        Operand::Temporary(temporary_slot) => match temporary_items.get(temporary_slot as usize) {
            Some(PhpValue::Int(int_value)) => Some(*int_value),
            _ => None,
        },
        Operand::Constant(constant_index) => match constant_items.get(constant_index as usize) {
            Some(PhpValue::Int(int_value)) => Some(*int_value),
            _ => None,
        },
    }
}

/// The value an operand holds, when it isn't a reference (or an unset
/// variable).
#[inline(always)]
fn read_fast_value<'value>(
    operand_value: Operand,
    variable_items: &'value [Option<PhpValue>],
    temporary_items: &'value [PhpValue],
    constant_items: &'value [PhpValue],
) -> Option<&'value PhpValue> {
    let php_value = match operand_value {
        Operand::Variable(variable_slot) => variable_items.get(variable_slot as usize)?.as_ref()?,
        Operand::Temporary(temporary_slot) => temporary_items.get(temporary_slot as usize)?,
        Operand::Constant(constant_index) => constant_items.get(constant_index as usize)?,
    };
    (!matches!(php_value, PhpValue::Reference(_))).then_some(php_value)
}

/// Releases the temporaries the instruction at `instruction_index` reads
/// for the last time, as the slow path's `release_read_temporaries()`
/// does, when they hold only scalars and strings (releasing them can't
/// run anything). Returns false, releasing nothing, otherwise.
#[inline(always)]
fn release_fast_temporaries(
    release_table: &[Box<[u32]>],
    instruction_index: usize,
    temporary_items: &mut [PhpValue],
) -> bool {
    let Some(release_items) = release_table.get(instruction_index) else {
        return true;
    };
    if !release_items.iter().all(|temporary_slot| {
        temporary_items
            .get(*temporary_slot as usize)
            .is_none_or(|temporary_value| {
                is_scalar_without_drop(temporary_value)
                    || matches!(temporary_value, PhpValue::String(_))
            })
    }) {
        return false;
    }
    for temporary_slot in release_items.iter() {
        if let Some(released_value) = temporary_items.get_mut(*temporary_slot as usize) {
            drop(std::mem::take(released_value));
        }
    }
    true
}

/// `.` of two strings or ints (an int is its decimal digits); `None` for
/// any other value.
fn join_fast_text(left_value: &PhpValue, right_value: &PhpValue) -> Option<Vec<u8>> {
    fn measure_text(php_value: &PhpValue) -> Option<usize> {
        match php_value {
            PhpValue::String(string_value) => Some(string_value.get_byte_slice().len()),
            PhpValue::Int(_) => Some(20),
            _ => None,
        }
    }
    fn append_text(joined_bytes: &mut Vec<u8>, php_value: &PhpValue) {
        match php_value {
            PhpValue::String(string_value) => {
                joined_bytes.extend_from_slice(string_value.get_byte_slice())
            }
            PhpValue::Int(int_value) => {
                let _ = std::io::Write::write_fmt(joined_bytes, format_args!("{int_value}"));
            }
            _ => {}
        }
    }
    let joined_size = measure_text(left_value)? + measure_text(right_value)?;
    let mut joined_bytes = Vec::with_capacity(joined_size);
    append_text(&mut joined_bytes, left_value);
    append_text(&mut joined_bytes, right_value);
    Some(joined_bytes)
}

/// The number an operand holds, as a float: an int or a float. `None`
/// for anything else (or an unset variable).
#[inline(always)]
fn read_fast_float(
    operand_value: Operand,
    variable_items: &[Option<PhpValue>],
    temporary_items: &[PhpValue],
    constant_items: &[PhpValue],
) -> Option<f64> {
    let php_value = match operand_value {
        Operand::Variable(variable_slot) => variable_items.get(variable_slot as usize)?.as_ref()?,
        Operand::Temporary(temporary_slot) => temporary_items.get(temporary_slot as usize)?,
        Operand::Constant(constant_index) => constant_items.get(constant_index as usize)?,
    };
    match php_value {
        PhpValue::Int(int_value) => Some(*int_value as f64),
        PhpValue::Float(float_value) => Some(*float_value),
        _ => None,
    }
}

/// Whether an operand is true, for a bool, an int or null; `None` for
/// anything else (or an unset variable, which warns).
#[inline(always)]
fn read_fast_bool(
    operand_value: Operand,
    variable_items: &[Option<PhpValue>],
    temporary_items: &[PhpValue],
    constant_items: &[PhpValue],
) -> Option<bool> {
    let php_value = match operand_value {
        Operand::Variable(variable_slot) => variable_items.get(variable_slot as usize)?.as_ref()?,
        Operand::Temporary(temporary_slot) => temporary_items.get(temporary_slot as usize)?,
        Operand::Constant(constant_index) => constant_items.get(constant_index as usize)?,
    };
    match php_value {
        PhpValue::Bool(bool_value) => Some(*bool_value),
        PhpValue::Int(int_value) => Some(*int_value != 0),
        PhpValue::Null => Some(false),
        _ => None,
    }
}

/// Whether the next positional argument of a pending call goes to a
/// by-reference parameter, or the call is one whose parameters aren't
/// known here (`__call()`): the full `Send` instruction handles those.
#[inline(always)]
fn is_reference_position(pending_call: &PendingCall) -> bool {
    if pending_call.magic_name.is_some() {
        return true;
    }
    let CallTarget::User(function_handle) = &pending_call.call_target else {
        return false;
    };
    let parameter_items = &function_handle.get_function().parameter_items;
    let argument_position = pending_call.positional_items.len();
    match parameter_items.get(argument_position) {
        Some(parameter_info) => parameter_info.is_by_reference,
        None => parameter_items.last().is_some_and(|parameter_info| {
            parameter_info.is_variadic && parameter_info.is_by_reference
        }),
    }
}

/// The truth of an operand (`(bool)`) when it can't warn or run code and
/// reading it releases nothing: a scalar, or a string in a variable or a
/// constant (a temporary string goes the full way, which frees it).
#[inline(always)]
fn read_fast_truth(
    operand_value: Operand,
    variable_items: &[Option<PhpValue>],
    temporary_items: &[PhpValue],
    constant_items: &[PhpValue],
) -> Option<bool> {
    let php_value = match operand_value {
        Operand::Variable(variable_slot) => variable_items.get(variable_slot as usize)?.as_ref()?,
        Operand::Temporary(temporary_slot) => {
            let temporary_value = temporary_items.get(temporary_slot as usize)?;
            if !is_scalar_without_drop(temporary_value) {
                return None;
            }
            temporary_value
        }
        Operand::Constant(constant_index) => constant_items.get(constant_index as usize)?,
    };
    match php_value {
        PhpValue::Null => Some(false),
        PhpValue::Bool(bool_value) => Some(*bool_value),
        PhpValue::Int(int_value) => Some(*int_value != 0),
        PhpValue::Float(float_value) if !float_value.is_nan() => Some(*float_value != 0.0),
        PhpValue::String(string_value) => {
            Some(!matches!(string_value.get_byte_slice(), b"" | b"0"))
        }
        _ => None,
    }
}

/// Overwrites a slot that holds a scalar (the caller checked with
/// [`is_scalar_without_drop`]). A scalar owns nothing, so forgetting the
/// old value leaks nothing, and the compiler need not call the drop code
/// of `PhpValue`, which a plain assignment does on every store.
#[inline(always)]
fn store_fast_scalar(target_slot: &mut PhpValue, new_value: PhpValue) {
    std::mem::forget(std::mem::replace(target_slot, new_value));
}

/// Overwrites a variable that holds an int (the caller matched it) with
/// another int, without the drop code, like [`store_fast_scalar`].
#[inline(always)]
fn store_fast_variable(variable_slot: &mut Option<PhpValue>, new_int: i64) {
    std::mem::forget(variable_slot.replace(PhpValue::Int(new_int)));
}

/// Runs instructions on ints, bools and null for as long as it can, in one
/// tight loop: jumps, assigning a scalar, `++`/`--`, int arithmetic and
/// comparisons, float `+`, `-` and `*`, `+=` and the like, and releasing a temporary. It stops, leaving
/// `instruction_index` on the instruction `ScriptRunner::run_instruction`
/// must run, at the first instruction that is anything else: another
/// kind, a reference, an unset variable, int overflow, division by zero,
/// or a slot whose old value needs dropping. Nothing it runs can warn,
/// throw or release an object, so the per-instruction bookkeeping of the
/// main loop is not needed in between.
///
/// Only for a frame with no slot translation: it indexes the variables
/// directly.
#[inline(never)]
fn run_fast_instruction_items(current_frame: &mut CallFrame, instruction_items: &[Instruction]) {
    let variable_items = current_frame.variable_slot_items.as_mut_slice();
    let temporary_items = current_frame.temporary_slot_items.as_mut_slice();
    let constant_items = current_frame.function_cache.constant_value_items.as_slice();
    let passed_parameter_items = current_frame.passed_parameter_items.as_slice();
    let this_object = current_frame.this_object.as_ref();
    let pending_call_items = &mut current_frame.pending_call_items;
    let iterator_items = current_frame.iterator_items.as_mut_slice();
    let release_table = &current_frame.function_cache.release_table;
    let mut instruction_index = current_frame.instruction_index;
    while let Some(current_instruction) = instruction_items.get(instruction_index) {
        let previous_index = instruction_index;
        match current_instruction {
            // `$array[key]` on an array in a variable or a constant, with an
            // int or string key, when the element exists (or the read is
            // quiet): nothing can warn, and the container isn't copied.
            Instruction::FetchDimension {
                container_operand,
                key_operand,
                fetch_mode,
                result_slot,
            } => {
                let container_value = match *container_operand {
                    Operand::Variable(container_slot) => {
                        match variable_items.get(container_slot as usize) {
                            Some(Some(container_value)) => container_value,
                            _ => break,
                        }
                    }
                    Operand::Constant(constant_index) => {
                        match constant_items.get(constant_index as usize) {
                            Some(container_value) => container_value,
                            None => break,
                        }
                    }
                    Operand::Temporary(_) => break,
                };
                let PhpValue::Array(array_value) = container_value else {
                    break;
                };
                let key_value = match *key_operand {
                    Operand::Variable(key_slot) => match variable_items.get(key_slot as usize) {
                        Some(Some(key_value)) => key_value,
                        _ => break,
                    },
                    Operand::Constant(constant_index) => {
                        match constant_items.get(constant_index as usize) {
                            Some(key_value) => key_value,
                            None => break,
                        }
                    }
                    Operand::Temporary(key_slot) => match temporary_items.get(key_slot as usize) {
                        Some(key_value) if is_scalar_without_drop(key_value) => key_value,
                        _ => break,
                    },
                };
                let array_key = match key_value {
                    PhpValue::Int(int_key) => ArrayKey::Int(*int_key),
                    PhpValue::String(string_key) => {
                        ArrayKey::create_from_string(string_key.clone())
                    }
                    _ => break,
                };
                let is_quiet = matches!(
                    fetch_mode,
                    FetchMode::Quiet
                        | FetchMode::Write
                        | FetchMode::IssetCheck
                        | FetchMode::EmptyCheck
                );
                let result_value = match array_value.get_value(&array_key) {
                    Some(element_value) => element_value.resolve_reference(),
                    None if is_quiet => PhpValue::Null,
                    None => break,
                };
                let Some(target_slot) = temporary_items
                    .get_mut(*result_slot as usize)
                    .filter(|target_slot| is_scalar_without_drop(target_slot))
                else {
                    break;
                };
                store_fast_scalar(target_slot, result_value);
                instruction_index += 1;
            }
            // A positional argument for a by-value parameter: the value is
            // copied (a variable) or moved (a temporary) into the call.
            Instruction::SendVariable {
                variable_slot,
                name_index: None,
            } => {
                let Some(pending_call) = pending_call_items.last_mut() else {
                    break;
                };
                if is_reference_position(pending_call) {
                    break;
                }
                let argument_value = match variable_items.get(*variable_slot as usize) {
                    Some(Some(PhpValue::Reference(_))) | Some(None) | None => break,
                    Some(Some(slot_value)) => slot_value.clone(),
                };
                pending_call.positional_items.push(argument_value);
                instruction_index += 1;
            }
            Instruction::SendValue {
                value_operand,
                name_index: None,
                ..
            } => {
                let Some(pending_call) = pending_call_items.last_mut() else {
                    break;
                };
                if is_reference_position(pending_call) {
                    break;
                }
                let argument_value = match *value_operand {
                    Operand::Temporary(temporary_slot) => {
                        match temporary_items.get_mut(temporary_slot as usize) {
                            Some(temporary_value) => std::mem::take(temporary_value),
                            None => break,
                        }
                    }
                    Operand::Constant(constant_index) => {
                        match constant_items.get(constant_index as usize) {
                            Some(constant_value) => constant_value.clone(),
                            None => break,
                        }
                    }
                    Operand::Variable(_) => break,
                };
                pending_call.positional_items.push(argument_value);
                instruction_index += 1;
            }
            Instruction::JumpIfArgumentPassed {
                parameter_index,
                target_index,
            } => {
                let is_passed = passed_parameter_items
                    .get(*parameter_index as usize)
                    .copied()
                    .unwrap_or(false);
                instruction_index = if is_passed {
                    *target_index as usize
                } else {
                    instruction_index + 1
                };
            }
            // A result goes to a temporary only when its old value needs no
            // dropping (as for the instructions below).
            Instruction::ToBool {
                value_operand,
                result_slot,
            } => {
                let Some(bool_value) = read_fast_truth(
                    *value_operand,
                    variable_items,
                    temporary_items,
                    constant_items,
                ) else {
                    break;
                };
                let Some(target_slot) = temporary_items
                    .get_mut(*result_slot as usize)
                    .filter(|target_slot| is_scalar_without_drop(target_slot))
                else {
                    break;
                };
                store_fast_scalar(target_slot, PhpValue::Bool(bool_value));
                instruction_index += 1;
            }
            Instruction::Unary {
                unary_operator: nphp_compiler::bytecode::UnaryOperator::BoolNot,
                value_operand,
                result_slot,
            } => {
                let Some(bool_value) = read_fast_truth(
                    *value_operand,
                    variable_items,
                    temporary_items,
                    constant_items,
                ) else {
                    break;
                };
                let Some(target_slot) = temporary_items
                    .get_mut(*result_slot as usize)
                    .filter(|target_slot| is_scalar_without_drop(target_slot))
                else {
                    break;
                };
                store_fast_scalar(target_slot, PhpValue::Bool(!bool_value));
                instruction_index += 1;
            }
            Instruction::IssetVariable {
                variable_slot,
                result_slot,
            } => {
                let is_set = match variable_items.get(*variable_slot as usize) {
                    Some(None) => false,
                    Some(Some(PhpValue::Reference(_))) | None => break,
                    Some(Some(slot_value)) => !matches!(slot_value, PhpValue::Null),
                };
                let Some(target_slot) = temporary_items
                    .get_mut(*result_slot as usize)
                    .filter(|target_slot| is_scalar_without_drop(target_slot))
                else {
                    break;
                };
                store_fast_scalar(target_slot, PhpValue::Bool(is_set));
                instruction_index += 1;
            }
            Instruction::FetchThis { result_slot } => {
                let Some(this_object) = this_object else {
                    break;
                };
                let Some(target_slot) = temporary_items
                    .get_mut(*result_slot as usize)
                    .filter(|target_slot| is_scalar_without_drop(target_slot))
                else {
                    break;
                };
                store_fast_scalar(target_slot, PhpValue::Object(this_object.clone()));
                instruction_index += 1;
            }
            Instruction::Jump { target_index } => {
                instruction_index = *target_index as usize;
            }
            Instruction::JumpIfFalse {
                condition_operand,
                target_index,
            } => {
                let Some(condition_bool) = read_fast_bool(
                    *condition_operand,
                    variable_items,
                    temporary_items,
                    constant_items,
                ) else {
                    break;
                };
                instruction_index = if condition_bool {
                    instruction_index + 1
                } else {
                    *target_index as usize
                };
            }
            Instruction::JumpIfTrue {
                condition_operand,
                target_index,
            } => {
                let Some(condition_bool) = read_fast_bool(
                    *condition_operand,
                    variable_items,
                    temporary_items,
                    constant_items,
                ) else {
                    break;
                };
                instruction_index = if condition_bool {
                    *target_index as usize
                } else {
                    instruction_index + 1
                };
            }
            Instruction::Assign {
                variable_slot,
                value_operand,
                result_slot,
            } => {
                let source_value = match *value_operand {
                    Operand::Variable(source_slot) => {
                        match variable_items.get(source_slot as usize) {
                            Some(Some(source_value)) => source_value,
                            _ => break,
                        }
                    }
                    Operand::Temporary(source_slot) => {
                        match temporary_items.get(source_slot as usize) {
                            Some(source_value) => source_value,
                            None => break,
                        }
                    }
                    Operand::Constant(constant_index) => {
                        match constant_items.get(constant_index as usize) {
                            Some(source_value) => source_value,
                            None => break,
                        }
                    }
                };
                // Any value but a reference (read through) is copied as a
                // handle: a string, an array or an object costs a count.
                if matches!(
                    source_value,
                    PhpValue::Reference(_) | PhpValue::Uninitialized
                ) {
                    break;
                }
                // The variable must be unset or a scalar: a reference is
                // written through, and anything else is released.
                match variable_items.get(*variable_slot as usize) {
                    Some(None) => {}
                    Some(Some(current_value)) if is_scalar_without_drop(current_value) => {}
                    _ => break,
                }
                if let Some(result_slot) = *result_slot
                    && !temporary_items
                        .get(result_slot as usize)
                        .is_some_and(is_scalar_without_drop)
                {
                    break;
                }
                // As `take_operand()` does: a temporary is used up (moved,
                // so a string or an array isn't shared on the way).
                let assigned_value = match *value_operand {
                    Operand::Temporary(source_slot) => {
                        std::mem::take(&mut temporary_items[source_slot as usize])
                    }
                    _ => source_value.clone(),
                };
                if let Some(result_slot) = *result_slot {
                    store_fast_scalar(
                        &mut temporary_items[result_slot as usize],
                        assigned_value.clone(),
                    );
                }
                std::mem::forget(variable_items[*variable_slot as usize].replace(assigned_value));
                instruction_index += 1;
            }
            // `isset()` and `empty()` of a value read quietly (an element):
            // when the value read for the last time is a scalar or a
            // string, releasing it can't run anything.
            Instruction::IssetValue {
                value_operand,
                result_slot,
            }
            | Instruction::EmptyValue {
                value_operand,
                result_slot,
            } => {
                let Some(checked_value) = read_fast_value(
                    *value_operand,
                    variable_items,
                    temporary_items,
                    constant_items,
                )
                .or_else(|| match *value_operand {
                    // `isset()` reads quietly; `empty()`'s value warns.
                    Operand::Variable(variable_slot)
                        if matches!(current_instruction, Instruction::IssetValue { .. })
                            && matches!(variable_items.get(variable_slot as usize), Some(None)) =>
                    {
                        Some(&PhpValue::Null)
                    }
                    _ => None,
                }) else {
                    break;
                };
                let result_value = if matches!(current_instruction, Instruction::IssetValue { .. })
                {
                    !matches!(checked_value, PhpValue::Null)
                } else {
                    match checked_value {
                        PhpValue::Null => true,
                        PhpValue::Bool(bool_value) => !*bool_value,
                        PhpValue::Int(int_value) => *int_value == 0,
                        PhpValue::Float(float_value) if !float_value.is_nan() => {
                            *float_value == 0.0
                        }
                        PhpValue::String(string_value) => {
                            matches!(string_value.get_byte_slice(), b"" | b"0")
                        }
                        PhpValue::Array(array_value) => array_value.is_empty(),
                        _ => break,
                    }
                };
                if !temporary_items
                    .get(*result_slot as usize)
                    .is_some_and(is_scalar_without_drop)
                    || !release_fast_temporaries(release_table, instruction_index, temporary_items)
                {
                    break;
                }
                store_fast_scalar(
                    &mut temporary_items[*result_slot as usize],
                    PhpValue::Bool(result_value),
                );
                instruction_index += 1;
            }
            // The next element of a `foreach` by value over an array, when
            // the temporaries it fills hold nothing to release (the loop's
            // assignments moved the last ones out). The end of the loop
            // (which frees the iterator) is the slow path's.
            Instruction::ForeachNext {
                iterator_index,
                value_slot,
                key_slot,
                ..
            } => {
                let Some(Some(ForeachIterator::ByValue {
                    array_value,
                    next_position,
                })) = iterator_items.get_mut(*iterator_index as usize)
                else {
                    break;
                };
                if !temporary_items
                    .get(*value_slot as usize)
                    .is_some_and(is_scalar_without_drop)
                {
                    break;
                }
                if let Some(key_slot) = *key_slot
                    && !temporary_items
                        .get(key_slot as usize)
                        .is_some_and(is_scalar_without_drop)
                {
                    break;
                }
                let Some(entry_position) = array_value.find_next_position(*next_position) else {
                    break;
                };
                let Some((array_key, element_value)) =
                    array_value.get_entry_at_position(entry_position)
                else {
                    break;
                };
                let element_value = element_value.resolve_reference();
                *next_position = entry_position + 1;
                store_fast_scalar(&mut temporary_items[*value_slot as usize], element_value);
                if let Some(key_slot) = *key_slot {
                    store_fast_scalar(
                        &mut temporary_items[key_slot as usize],
                        match array_key {
                            ArrayKey::Int(int_key) => PhpValue::Int(int_key),
                            ArrayKey::String(string_key) => PhpValue::String(string_key),
                        },
                    );
                }
                instruction_index += 1;
            }
            Instruction::ReleaseTemporary { temporary_slot } => {
                let Some(released_slot) = temporary_items.get_mut(*temporary_slot as usize) else {
                    break;
                };
                if !is_scalar_without_drop(released_slot) {
                    break;
                }
                store_fast_scalar(released_slot, PhpValue::Null);
                instruction_index += 1;
            }
            Instruction::StepVariable {
                step_kind,
                variable_slot,
                result_slot,
            } => {
                let Some(Some(PhpValue::Int(current_int))) =
                    variable_items.get(*variable_slot as usize)
                else {
                    break;
                };
                let current_int = *current_int;
                let is_increment =
                    matches!(step_kind, StepKind::PreIncrement | StepKind::PostIncrement);
                let Some(updated_int) = (if is_increment {
                    current_int.checked_add(1)
                } else {
                    current_int.checked_sub(1)
                }) else {
                    break;
                };
                if let Some(result_slot) = *result_slot {
                    let Some(target_slot) = temporary_items.get_mut(result_slot as usize) else {
                        break;
                    };
                    if !is_scalar_without_drop(target_slot) {
                        break;
                    }
                    let is_prefix =
                        matches!(step_kind, StepKind::PreIncrement | StepKind::PreDecrement);
                    store_fast_scalar(
                        target_slot,
                        PhpValue::Int(if is_prefix { updated_int } else { current_int }),
                    );
                }
                store_fast_variable(&mut variable_items[*variable_slot as usize], updated_int);
                // The `$i++` of a `for` loop is followed by the jump back
                // to its condition: take it now.
                instruction_index = match instruction_items.get(instruction_index + 1) {
                    Some(Instruction::Jump { target_index }) => *target_index as usize,
                    _ => instruction_index + 1,
                };
            }
            Instruction::Binary {
                binary_operator,
                left_operand,
                right_operand,
                result_slot,
            } => {
                match binary_operator {
                    // `.` of strings and ints: nothing can warn or call code.
                    BinaryOperator::Concat => {
                        let Some(target_slot) = temporary_items.get(*result_slot as usize) else {
                            break;
                        };
                        if !is_scalar_without_drop(target_slot) {
                            break;
                        }
                        let (Some(left_value), Some(right_value)) = (
                            read_fast_value(
                                *left_operand,
                                variable_items,
                                temporary_items,
                                constant_items,
                            ),
                            read_fast_value(
                                *right_operand,
                                variable_items,
                                temporary_items,
                                constant_items,
                            ),
                        ) else {
                            break;
                        };
                        let Some(joined_bytes) = join_fast_text(left_value, right_value) else {
                            break;
                        };
                        let joined_value = PhpValue::String(PhpString::from(joined_bytes));
                        // Past `memory_limit`: the slow path runs the
                        // instruction again and stops the script at it.
                        if nphp_runtime::allocation_counter::has_pending_interrupt() {
                            drop(joined_value);
                            break;
                        }
                        store_fast_scalar(
                            &mut temporary_items[*result_slot as usize],
                            joined_value,
                        );
                        // The operands read for the last time go, as the
                        // slow path's `release_read_temporaries()` does
                        // (strings and ints: nothing else can run).
                        if let Some(release_items) = release_table.get(instruction_index) {
                            for temporary_slot in release_items.iter() {
                                if let Some(released_value) =
                                    temporary_items.get_mut(*temporary_slot as usize)
                                {
                                    drop(std::mem::take(released_value));
                                }
                            }
                        }
                        instruction_index += 1;
                        continue;
                    }
                    // `===` and `!==` of two strings compare bytes.
                    BinaryOperator::Identical | BinaryOperator::NotIdentical => {
                        if let (
                            Some(PhpValue::String(left_text)),
                            Some(PhpValue::String(right_text)),
                        ) = (
                            read_fast_value(
                                *left_operand,
                                variable_items,
                                temporary_items,
                                constant_items,
                            ),
                            read_fast_value(
                                *right_operand,
                                variable_items,
                                temporary_items,
                                constant_items,
                            ),
                        ) {
                            let is_same = left_text.get_byte_slice() == right_text.get_byte_slice();
                            let Some(target_slot) = temporary_items.get(*result_slot as usize)
                            else {
                                break;
                            };
                            if !is_scalar_without_drop(target_slot) {
                                break;
                            }
                            let compared_bool = if *binary_operator == BinaryOperator::Identical {
                                is_same
                            } else {
                                !is_same
                            };
                            if let Some(release_items) = release_table.get(instruction_index) {
                                for temporary_slot in release_items.iter() {
                                    if let Some(released_value) =
                                        temporary_items.get_mut(*temporary_slot as usize)
                                    {
                                        drop(std::mem::take(released_value));
                                    }
                                }
                            }
                            store_fast_scalar(
                                &mut temporary_items[*result_slot as usize],
                                PhpValue::Bool(compared_bool),
                            );
                            instruction_index += 1;
                            continue;
                        }
                    }
                    _ => {}
                }
                let (Some(left_int), Some(right_int)) = (
                    read_fast_int(
                        *left_operand,
                        variable_items,
                        temporary_items,
                        constant_items,
                    ),
                    read_fast_int(
                        *right_operand,
                        variable_items,
                        temporary_items,
                        constant_items,
                    ),
                ) else {
                    // Not two ints: `+`, `-` and `*` with a float on
                    // either side are plain float arithmetic.
                    let (Some(left_float), Some(right_float)) = (
                        read_fast_float(
                            *left_operand,
                            variable_items,
                            temporary_items,
                            constant_items,
                        ),
                        read_fast_float(
                            *right_operand,
                            variable_items,
                            temporary_items,
                            constant_items,
                        ),
                    ) else {
                        break;
                    };
                    let computed_float = match binary_operator {
                        BinaryOperator::Add => left_float + right_float,
                        BinaryOperator::Subtract => left_float - right_float,
                        BinaryOperator::Multiply => left_float * right_float,
                        _ => break,
                    };
                    let Some(target_slot) = temporary_items.get_mut(*result_slot as usize) else {
                        break;
                    };
                    if !is_scalar_without_drop(target_slot) {
                        break;
                    }
                    store_fast_scalar(target_slot, PhpValue::Float(computed_float));
                    instruction_index += 1;
                    continue;
                };
                let Some(target_slot) = temporary_items.get_mut(*result_slot as usize) else {
                    break;
                };
                if !is_scalar_without_drop(target_slot) {
                    break;
                }
                let compared_bool = match binary_operator {
                    BinaryOperator::Less => left_int < right_int,
                    BinaryOperator::LessEqual => left_int <= right_int,
                    BinaryOperator::Equal | BinaryOperator::Identical => left_int == right_int,
                    BinaryOperator::NotEqual | BinaryOperator::NotIdentical => {
                        left_int != right_int
                    }
                    _ => {
                        let Some(computed_int) =
                            compute_fast_int(*binary_operator, left_int, right_int)
                        else {
                            break;
                        };
                        store_fast_scalar(target_slot, PhpValue::Int(computed_int));
                        instruction_index += 1;
                        continue;
                    }
                };
                store_fast_scalar(target_slot, PhpValue::Bool(compared_bool));
                // A comparison is nearly always followed by the jump that
                // tests it: do both at once.
                instruction_index = match instruction_items.get(instruction_index + 1) {
                    Some(Instruction::JumpIfFalse {
                        condition_operand: Operand::Temporary(condition_slot),
                        target_index,
                    }) if condition_slot == result_slot => {
                        if compared_bool {
                            instruction_index + 2
                        } else {
                            *target_index as usize
                        }
                    }
                    Some(Instruction::JumpIfTrue {
                        condition_operand: Operand::Temporary(condition_slot),
                        target_index,
                    }) if condition_slot == result_slot => {
                        if compared_bool {
                            *target_index as usize
                        } else {
                            instruction_index + 2
                        }
                    }
                    _ => instruction_index + 1,
                };
            }
            Instruction::CompoundAssign {
                binary_operator,
                variable_slot,
                value_operand,
                result_slot,
            } => {
                let Some(right_int) = read_fast_int(
                    *value_operand,
                    variable_items,
                    temporary_items,
                    constant_items,
                ) else {
                    break;
                };
                let Some(Some(PhpValue::Int(left_int))) =
                    variable_items.get(*variable_slot as usize)
                else {
                    break;
                };
                let Some(updated_int) = compute_fast_int(*binary_operator, *left_int, right_int)
                else {
                    break;
                };
                if let Some(result_slot) = *result_slot {
                    let Some(target_slot) = temporary_items.get_mut(result_slot as usize) else {
                        break;
                    };
                    if !is_scalar_without_drop(target_slot) {
                        break;
                    }
                    // `$a += $b;` as a statement: the result is released
                    // by the next instruction, so do both at once.
                    if matches!(
                        instruction_items.get(instruction_index + 1),
                        Some(Instruction::ReleaseTemporary { temporary_slot })
                            if *temporary_slot == result_slot
                    ) {
                        store_fast_scalar(target_slot, PhpValue::Null);
                        instruction_index += 1;
                    } else {
                        store_fast_scalar(target_slot, PhpValue::Int(updated_int));
                    }
                }
                store_fast_variable(&mut variable_items[*variable_slot as usize], updated_int);
                instruction_index += 1;
            }
            _ => break,
        }
        // A jump back (a loop): the timeout or the memory limit stops the
        // script here, as php-src checks `EG(vm_interrupt)` on backward
        // jumps; the slow path reports it.
        if instruction_index <= previous_index
            && nphp_runtime::allocation_counter::has_pending_interrupt()
        {
            break;
        }
    }
    current_frame.instruction_index = instruction_index;
}

/// Whether [`run_fast_instruction_items`] has a case for the instruction
/// (keep the two in step: an instruction missing here only runs slower).
#[inline(always)]
fn may_run_fast(current_instruction: &Instruction) -> bool {
    matches!(
        current_instruction,
        Instruction::FetchDimension { .. }
            | Instruction::SendVariable { .. }
            | Instruction::SendValue { .. }
            | Instruction::JumpIfArgumentPassed { .. }
            | Instruction::ToBool { .. }
            | Instruction::Unary { .. }
            | Instruction::IssetVariable { .. }
            | Instruction::FetchThis { .. }
            | Instruction::Jump { .. }
            | Instruction::JumpIfFalse { .. }
            | Instruction::JumpIfTrue { .. }
            | Instruction::Assign { .. }
            | Instruction::IssetValue { .. }
            | Instruction::EmptyValue { .. }
            | Instruction::ForeachNext { .. }
            | Instruction::ReleaseTemporary { .. }
            | Instruction::StepVariable { .. }
            | Instruction::Binary { .. }
            | Instruction::CompoundAssign { .. }
    )
}

/// Int arithmetic whose result is an int: `None` for overflow (PHP gives a
/// float), a zero divisor (PHP throws) and the other operators.
#[inline(always)]
fn compute_fast_int(binary_operator: BinaryOperator, left_int: i64, right_int: i64) -> Option<i64> {
    match binary_operator {
        BinaryOperator::Add => left_int.checked_add(right_int),
        BinaryOperator::Subtract => left_int.checked_sub(right_int),
        BinaryOperator::Multiply => left_int.checked_mul(right_int),
        // `PHP_INT_MIN % -1` is 0 in PHP; `checked_rem` overflows there.
        BinaryOperator::Modulo => {
            (right_int != 0).then(|| left_int.checked_rem(right_int).unwrap_or(0))
        }
        BinaryOperator::BitAnd => Some(left_int & right_int),
        BinaryOperator::BitOr => Some(left_int | right_int),
        BinaryOperator::BitXor => Some(left_int ^ right_int),
        BinaryOperator::Spaceship => Some(match left_int.cmp(&right_int) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        }),
        _ => None,
    }
}

pub(super) fn convert_constant_value(constant_value: &ConstantValue) -> PhpValue {
    match constant_value {
        ConstantValue::Null => PhpValue::Null,
        ConstantValue::Bool(bool_value) => PhpValue::Bool(*bool_value),
        ConstantValue::Int(int_value) => PhpValue::Int(*int_value),
        ConstantValue::Float(float_value) => PhpValue::Float(*float_value),
        ConstantValue::String(string_byte_box) => {
            PhpValue::String(PhpString::from(&string_byte_box[..]))
        }
    }
}

fn read_constant_name(compiled_function: &CompiledFunction, name_index: u32) -> &[u8] {
    match &compiled_function.constant_items[name_index as usize] {
        ConstantValue::String(name_byte_box) => name_byte_box,
        other_constant => unreachable!("a name constant is a string, got {other_constant:?}"),
    }
}

/// Finds the file `include 'path'` means, as PHP does: an absolute path
/// as it is; `./` and `../` paths from the current directory; other
/// relative paths in each `include_path` folder (`.` being the current
/// directory), then in the including file's own folder.
fn resolve_include_path(
    file_access: &dyn FileAccess,
    path_text: &str,
    includer_path: &str,
    include_path: &str,
) -> Option<std::path::PathBuf> {
    let requested_path = std::path::Path::new(path_text);
    let current_dir = std::env::current_dir().ok()?;
    let candidate_items: Vec<std::path::PathBuf> = if requested_path.is_absolute() {
        vec![requested_path.to_path_buf()]
    } else if path_text.starts_with("./") || path_text.starts_with("../") {
        vec![current_dir.join(requested_path)]
    } else {
        let mut candidate_items: Vec<std::path::PathBuf> = include_path
            .split(':')
            .filter(|include_folder| !include_folder.is_empty())
            .map(|include_folder| {
                if include_folder == "." {
                    current_dir.join(requested_path)
                } else {
                    std::path::Path::new(include_folder).join(requested_path)
                }
            })
            .collect();
        if let Some(includer_folder) = std::path::Path::new(includer_path).parent() {
            candidate_items.push(includer_folder.join(requested_path));
        }
        candidate_items
    };
    candidate_items
        .into_iter()
        .find(|candidate_path| file_access.is_regular_file(candidate_path))
        .and_then(|candidate_path| {
            crate::unit_cache::find_real_path(&candidate_path, |candidate_path| {
                file_access.canonicalize_path(candidate_path).ok()
            })
        })
}

/// The key of a constant: its namespace is case-insensitive, its own name
/// case-sensitive (`A\B\NAME` and `a\b\NAME` are the same constant).
fn normalize_constant_name(constant_name: &[u8]) -> Vec<u8> {
    match constant_name
        .iter()
        .rposition(|name_byte| *name_byte == b'\\')
    {
        Some(split_index) => {
            let mut normalized_name = constant_name[..split_index].to_ascii_lowercase();
            normalized_name.extend_from_slice(&constant_name[split_index..]);
            normalized_name
        }
        None => constant_name.to_vec(),
    }
}

/// Marks the arguments of `#[\SensitiveParameter]` parameters. A
/// sensitive variadic parameter hides every argument it collects.
fn hide_sensitive_arguments(
    trace_argument_items: &mut [TraceArgument],
    parameter_items: &[ParameterInfo],
) {
    let variadic_parameter = parameter_items
        .last()
        .filter(|parameter_info| parameter_info.is_variadic);
    for (argument_position, trace_argument) in trace_argument_items.iter_mut().enumerate() {
        let parameter_info = if trace_argument.argument_name.is_some() {
            variadic_parameter
        } else {
            parameter_items
                .get(argument_position)
                .filter(|parameter_info| !parameter_info.is_variadic)
                .or(variadic_parameter)
        };
        trace_argument.is_sensitive =
            parameter_info.is_some_and(|parameter_info| parameter_info.is_sensitive);
    }
}

/// The key a visible property has in an object's property table: the
/// name itself, or the mangled name of a protected (`\0*\0name`) or
/// private (`\0Class\0name`) property.
fn find_property_table_key(property_table: &PhpArray, property_key: &ArrayKey) -> Option<ArrayKey> {
    if property_table.get_value(property_key).is_some() {
        return Some(property_key.clone());
    }
    let ArrayKey::String(property_name) = property_key else {
        return None;
    };
    let mut name_suffix = vec![0u8];
    name_suffix.extend_from_slice(property_name.get_byte_slice());
    property_table
        .iterate_entry_items()
        .map(|(table_key, _)| table_key)
        .find(|table_key| match table_key {
            ArrayKey::String(table_name) => {
                let table_bytes = table_name.get_byte_slice();
                table_bytes.first() == Some(&0)
                    && table_bytes.len() > name_suffix.len()
                    && table_bytes.ends_with(&name_suffix)
            }
            ArrayKey::Int(_) => false,
        })
}
