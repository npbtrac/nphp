//! The API every nphp extension registers through.
//!
//! An extension is an [`ExtensionModule`]: a PHP stub that declares its
//! functions and classes (like php-src's `.stub.php` files), and the Rust
//! handlers that run them. The engine compiles the stub, so a built-in
//! function gets PHP's own argument handling for free: named arguments,
//! default values, by-reference parameters, variadics, and the coercion
//! and `TypeError`s of each parameter's declared type. A handler then
//! reads arguments that already have the declared type.
//!
//! The built-in extensions use only this crate, the same as an extension
//! from another repository would, so none of them depends on the engine's
//! internals. Everything they need from the engine (output, warnings,
//! calling PHP code, creating objects, INI settings, the file tree) goes
//! through [`NativeContext`].

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::rc::Rc;

mod call_stack;
pub mod code_cache;
mod engine_description;
mod file_access;
pub mod ini_syntax;
mod internal_iterator;
pub mod log_time;
pub mod module_info;
pub mod php_stream;
pub mod sapi_request;
pub mod virtual_path;

pub use call_stack::{
    check_stack_limit, describe_stack_error, read_remaining_stack, remember_stack_base,
};
pub use engine_description::{
    AttributeDescription, AttributeSource, ClassDescription, ClassKind, ClosureDescription,
    ConstantDescription, ExtensionDescription, FiberDescription, FiberStatus, FunctionDescription,
    FunctionTarget, GeneratorDescription, GlobalConstantDescription, MemberAccess,
    ParameterDescription, PropertyDescription, SourceLocation, TypeDescription, TypePart,
};
pub use file_access::{
    AccessMode, DiskFileAccess, DiskSpace, FileAccess, FileKind, FileLockKind, FileMetadata,
    FileOpenOption, FileWriteError, FileWriteMode, OpenFile,
};
pub use internal_iterator::{
    InternalIteratorPayload, IterationCursor, create_internal_iterator, read_internal_iterator,
};
pub use nphp_runtime;
pub use nphp_runtime::php_object::ObjectPayload;
pub use nphp_runtime::{
    ArrayKey, DiagnosticLevel, LazyKind, LazyState, ObjectHandle, PhpArray, PhpReference,
    PhpString, PhpValue, ResourceHandle, RuntimeDiagnostic, RuntimeSetting,
};

/// What a handler returns: the function's return value, or an error to
/// throw.
pub type NativeResult = Result<PhpValue, NativeError>;

/// A Rust function that runs a built-in function or method.
pub type NativeHandler = fn(&mut dyn NativeContext) -> NativeResult;

/// Makes the Rust data of a new object.
pub type PayloadMaker = fn() -> Rc<dyn ObjectPayload>;

/// Adds an extension's constants (name and value) to the list.
pub type ConstantAdder = fn(&mut Vec<(String, PhpValue)>);

/// One extension: what `extension_loaded()` and `nphp -m` list.
pub struct ExtensionModule {
    /// The name as PHP reports it: `standard`, `pcre`, `SPL`, `date`.
    pub extension_name: &'static str,
    /// What `phpversion('name')` returns; bundled extensions report the
    /// PHP version.
    pub extension_version: &'static str,
    /// PHP declarations of the extension's functions and classes. Each
    /// function or method whose name is in [`Self::function_items`] or
    /// [`Self::method_items`] runs its handler; any other keeps its PHP
    /// body. Constants come from [`Self::constant_items`].
    pub stub_source: &'static str,
    /// Function handlers, by the function's name as declared.
    pub function_items: &'static [(&'static str, NativeHandler)],
    /// Method handlers: class name, method name, handler.
    pub method_items: &'static [(&'static str, &'static str, NativeHandler)],
    /// Classes whose objects carry Rust data.
    pub class_items: &'static [NativeClass],
    /// Adds the extension's constants.
    pub constant_items: Option<ConstantAdder>,
    /// The INI settings the extension owns, with their defaults.
    pub ini_items: &'static [IniEntry],
    /// The stream wrappers the extension adds (zlib's `compress.zlib`).
    pub stream_wrapper_items: &'static [php_stream::NativeWrapperEntry],
    /// The stream filters the extension adds (zlib's `zlib.*`).
    pub stream_filter_items: &'static [php_stream::NativeFilterEntry],
    /// The socket transports the extension adds (openssl's `ssl`, `tls`).
    pub socket_transport_items: &'static [php_stream::socket_crypto::NativeTransportEntry],
}

impl std::fmt::Debug for ExtensionModule {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "ExtensionModule({})", self.extension_name)
    }
}

impl PartialEq for ExtensionModule {
    fn eq(&self, other_module: &Self) -> bool {
        std::ptr::eq(self, other_module)
    }
}

impl Eq for ExtensionModule {}

/// A built-in class whose objects carry Rust data.
#[derive(Clone, Copy)]
pub struct NativeClass {
    pub class_name: &'static str,
    /// Makes the data of a new object of this class (or a subclass),
    /// before its constructor runs.
    pub create_payload: Option<PayloadMaker>,
}

thread_local! {
    static INI_STARTUP_STAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Marks whether INI checks run for the startup values (`-d`, php.ini:
/// php-src's `ZEND_INI_STAGE_STARTUP`) rather than for `ini_set()`.
pub fn set_ini_startup_stage(is_startup: bool) {
    INI_STARTUP_STAGE.with(|stage_cell| stage_cell.set(is_startup));
}

/// Whether an INI check runs for a startup value (see
/// [`set_ini_startup_stage`]); a check that refuses some changes only at
/// run time (`phar.readonly`) asks this.
pub fn is_ini_startup_stage() -> bool {
    INI_STARTUP_STAGE.with(std::cell::Cell::get)
}

thread_local! {
    static INI_CHECK_OUTPUT_START: std::cell::RefCell<Option<(String, u32)>> =
        const { std::cell::RefCell::new(None) };
    static INI_CHECK_DIAGNOSTIC_ITEMS: std::cell::RefCell<Vec<IniCheckDiagnostic>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Sets where script output started (file and line), or `None` before
/// any: the engine sets it before it runs an INI check, so a check that
/// refuses changes once the headers are sent (php-src's
/// `SG(headers_sent)`, as the session settings do) can tell. A check gets
/// no [`NativeContext`], hence this side channel.
pub fn set_ini_output_start(output_start: Option<(String, u32)>) {
    INI_CHECK_OUTPUT_START.with(|start_cell| *start_cell.borrow_mut() = output_start);
}

/// Where script output started, for an INI check (see
/// [`set_ini_output_start`]).
pub fn read_ini_output_start() -> Option<(String, u32)> {
    INI_CHECK_OUTPUT_START.with(|start_cell| start_cell.borrow().clone())
}

/// A message an INI check reports besides the warning of its result
/// (`session.sid_length`'s deprecation, a malformed quantity's warning).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IniCheckDiagnostic {
    pub diagnostic_level: DiagnosticLevel,
    pub diagnostic_message: String,
    /// Whether the message gets the function's name in front, as
    /// php-src's `php_error_docref()` writes it ("ini_set(): ...", "PHP
    /// Startup: ..."), rather than standing alone (`zend_error()`).
    pub has_function_prefix: bool,
}

/// Reports a message from an INI check: the engine shows it, in order,
/// once the check returns (before the check's own warning).
pub fn report_ini_diagnostic(ini_diagnostic: IniCheckDiagnostic) {
    INI_CHECK_DIAGNOSTIC_ITEMS.with(|diagnostic_cell| {
        diagnostic_cell.borrow_mut().push(ini_diagnostic);
    });
}

/// The messages INI checks reported since the last call (the engine
/// calls this after each check).
pub fn take_ini_diagnostic_items() -> Vec<IniCheckDiagnostic> {
    INI_CHECK_DIAGNOSTIC_ITEMS
        .with(|diagnostic_cell| std::mem::take(&mut *diagnostic_cell.borrow_mut()))
}

/// Checks a new value of an INI setting (php-src's `on_modify` handler):
/// `Err` with the warning's text rejects it and keeps the current value.
/// Gets the new value and the current one.
pub type IniValueChecker = fn(&PhpString, &PhpString) -> Result<(), String>;

/// An INI setting and its default value.
pub struct IniEntry {
    pub setting_name: &'static str,
    pub default_value: &'static str,
    /// Checks a value set with `-d` (a "PHP Startup" warning) or
    /// `ini_set()` (a warning and false); an empty error text rejects
    /// without a warning. `None` accepts any.
    pub check_value: Option<IniValueChecker>,
    /// The deprecation reported when the setting is set.
    pub setting_deprecation: Option<IniDeprecation>,
}

/// A deprecated INI setting's message and when PHP reports it.
#[derive(Debug, Clone, Copy)]
pub struct IniDeprecation {
    /// "Use of mbstring.internal_encoding is deprecated".
    pub deprecation_text: &'static str,
    pub deprecation_timing: DeprecationTiming,
}

/// When a deprecated INI setting reports its deprecation, as its php-src
/// update handler does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeprecationTiming {
    /// Whenever it is set, with `-d` (a "PHP Startup" deprecation) or
    /// `ini_set()`, before the value is checked (mbstring's settings).
    BeforeCheck,
    /// Only with `ini_set()`, once the check accepts the value (iconv's
    /// settings: their handlers report it at the runtime stage only).
    RuntimeAfterCheck,
}

/// An arithmetic operator, applied with PHP's own rules
/// ([`NativeContext::apply_arithmetic`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArithmeticOperator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
    Power,
}

/// Why a built-in function stopped early.
pub enum NativeError {
    /// Throw a new exception of this built-in class (`TypeError`,
    /// `ValueError`, `ArgumentCountError`, ...), created where the
    /// function was called.
    Throw {
        class_name: String,
        error_message: String,
    },
    /// Throw this object.
    ThrowObject(ObjectHandle),
    /// An error from PHP code the function called (a callback that threw,
    /// `exit()`): the engine carries on with it.
    Pending(Box<dyn Any>),
}

impl NativeError {
    pub fn create_throw(class_name: &str, error_message: impl Into<String>) -> Self {
        NativeError::Throw {
            class_name: class_name.to_string(),
            error_message: error_message.into(),
        }
    }

    pub fn create_type_error(error_message: impl Into<String>) -> Self {
        Self::create_throw("TypeError", error_message)
    }

    pub fn create_value_error(error_message: impl Into<String>) -> Self {
        Self::create_throw("ValueError", error_message)
    }

    /// The function stops because the request passed `memory_limit`
    /// (`nphp_runtime::allocation_counter::has_pending_limit_error()`):
    /// the engine reports PHP's fatal error as soon as it returns.
    pub fn create_limit_error() -> Self {
        NativeError::Pending(Box::new(()))
    }
}

impl std::fmt::Debug for NativeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NativeError::Throw {
                class_name,
                error_message,
            } => write!(formatter, "Throw({class_name}: {error_message})"),
            NativeError::ThrowObject(_) => write!(formatter, "ThrowObject"),
            NativeError::Pending(_) => write!(formatter, "Pending"),
        }
    }
}

/// What `isset()` or `empty()` asks of a computed property
/// ([`NativePropertyHandler::has_property`]), php-src's `has_set_exists`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyCheckKind {
    /// `isset()`: the property exists and isn't null.
    IsSet,
    /// `empty()`: the property's value is truthy.
    NotEmpty,
}

/// The property handlers of an internal class that computes some of its
/// properties itself (php-src's `read_property`, `write_property`,
/// `has_property`, `unset_property` and `get_debug_info` object handlers,
/// as DOM's are). An object's payload gives them with
/// [`ObjectPayload::get_property_handler`]; the engine asks them first,
/// and each answers `None` for a property it doesn't compute, which then
/// goes on as usual.
pub struct NativePropertyHandler {
    /// `$o->p`: the property's value, or the error reading it.
    pub read_property: PropertyReader,
    /// `$o->p = $v`.
    pub write_property: PropertyWriter,
    /// `isset($o->p)` and `empty($o->p)` (true when the property is set,
    /// or, for `empty()`, truthy).
    pub has_property: PropertyChecker,
    /// `unset($o->p)`.
    pub unset_property: PropertyRemover,
    /// What `var_dump()` and `print_r()` show after the object's own
    /// properties (php-src's `get_debug_info`); `None` to show only them.
    pub collect_debug_items: DebugItemCollector,
    /// `$o[$k]` (and `isset($o[$k])`) on an object that isn't an
    /// `ArrayAccess` (php-src's `read_dimension` handler): the element,
    /// null when it is missing; `None` for the usual error.
    pub read_dimension: Option<DimensionReader>,
    /// Whether [`Self::collect_debug_items`]'s entries are all that
    /// `var_dump()` shows (php-src's `get_debug_info` building a new
    /// array, as mysqli's does), rather than coming after the object's own
    /// properties.
    pub replaces_shown_properties: bool,
    /// `$o->p` read quietly: in `isset($o->p->q)`, `$o->p ?? $d` (php-src's
    /// `read_property` with `BP_VAR_IS`); `None` to use
    /// [`Self::read_property`].
    pub read_quiet_property: Option<PropertyReader>,
    /// php-src's `get_property_ptr_ptr` for the property a write goes
    /// into (`$o->p->q = $v`, `$o->p[] = $v`, `$o->p .= $v`): `Some` with
    /// a temporary value the write works on (changes to a scalar are
    /// lost), `None` (php-src's NULL pointer) to work on what
    /// [`Self::read_property`] gives. SimpleXML creates the missing
    /// element here.
    pub fetch_property_pointer: Option<PropertyReader>,
    /// `$o[$k]` fetched for a write deeper in (`$o[$k]->p = $v`,
    /// `$o[$k][] = $v`, `$o[]->p = $v` with no key: php-src's
    /// `read_dimension` with `BP_VAR_W`); `None` to use
    /// [`Self::read_dimension`].
    pub fetch_write_dimension: Option<DimensionFetcher>,
    /// `$o[$k] = $v` and `$o[] = $v` (no key) on an object that isn't an
    /// `ArrayAccess` (php-src's `write_dimension`); `None` for the usual
    /// handling.
    pub write_dimension: Option<DimensionWriter>,
    /// `isset($o[$k])` and `empty($o[$k])` (php-src's `has_dimension`):
    /// true when the element is set, or, for `empty()`, not empty.
    pub has_dimension: Option<DimensionChecker>,
    /// `unset($o[$k])` (php-src's `unset_dimension`).
    pub unset_dimension: Option<DimensionRemover>,
    /// The properties `var_export()`, `(array)`, `json_encode()` and
    /// `get_object_vars()` see (php-src's `get_properties`), instead of the
    /// object's own; `None` from the hook to use them.
    pub collect_property_items: Option<PropertyTableCollector>,
}

impl NativePropertyHandler {
    /// Handlers that compute nothing, to fill the fields a class doesn't
    /// use (`..NativePropertyHandler::EMPTY_HANDLER`).
    pub const EMPTY_HANDLER: NativePropertyHandler = NativePropertyHandler {
        read_property: |_, _, _| None,
        write_property: |_, _, _, _| None,
        has_property: |_, _, _, _| None,
        unset_property: |_, _, _| None,
        collect_debug_items: |_, _| None,
        read_dimension: None,
        replaces_shown_properties: false,
        read_quiet_property: None,
        fetch_property_pointer: None,
        fetch_write_dimension: None,
        write_dimension: None,
        has_dimension: None,
        unset_dimension: None,
        collect_property_items: None,
    };
}

/// [`NativePropertyHandler::read_dimension`].
pub type DimensionReader =
    fn(&mut dyn NativeContext, &ObjectHandle, &PhpValue) -> Option<NativeResult>;
/// [`NativePropertyHandler::fetch_write_dimension`]: the key is `None`
/// for `$o[]`.
pub type DimensionFetcher =
    fn(&mut dyn NativeContext, &ObjectHandle, Option<&PhpValue>) -> Option<NativeResult>;
/// [`NativePropertyHandler::write_dimension`]: the key is `None` for
/// `$o[] = $v`.
pub type DimensionWriter = fn(
    &mut dyn NativeContext,
    &ObjectHandle,
    Option<&PhpValue>,
    PhpValue,
) -> Option<Result<(), NativeError>>;
/// [`NativePropertyHandler::has_dimension`].
pub type DimensionChecker = fn(
    &mut dyn NativeContext,
    &ObjectHandle,
    &PhpValue,
    PropertyCheckKind,
) -> Option<Result<bool, NativeError>>;
/// [`NativePropertyHandler::unset_dimension`].
pub type DimensionRemover =
    fn(&mut dyn NativeContext, &ObjectHandle, &PhpValue) -> Option<Result<(), NativeError>>;
/// [`NativePropertyHandler::collect_property_items`].
pub type PropertyTableCollector =
    fn(&mut dyn NativeContext, &ObjectHandle) -> Option<Result<PhpArray, NativeError>>;

/// [`NativePropertyHandler::read_property`].
pub type PropertyReader =
    fn(&mut dyn NativeContext, &ObjectHandle, &PhpString) -> Option<NativeResult>;
/// [`NativePropertyHandler::write_property`].
pub type PropertyWriter = fn(
    &mut dyn NativeContext,
    &ObjectHandle,
    &PhpString,
    PhpValue,
) -> Option<Result<(), NativeError>>;
/// [`NativePropertyHandler::has_property`].
pub type PropertyChecker = fn(
    &mut dyn NativeContext,
    &ObjectHandle,
    &PhpString,
    PropertyCheckKind,
) -> Option<Result<bool, NativeError>>;
/// [`NativePropertyHandler::unset_property`].
pub type PropertyRemover =
    fn(&mut dyn NativeContext, &ObjectHandle, &PhpString) -> Option<Result<(), NativeError>>;
/// [`NativePropertyHandler::collect_debug_items`].
pub type DebugItemCollector =
    fn(&mut dyn NativeContext, &ObjectHandle) -> Option<Vec<(ArrayKey, PhpValue)>>;

/// The property handlers of an object, if its payload has some.
pub fn find_property_handler(
    object_handle: &ObjectHandle,
) -> Option<&'static NativePropertyHandler> {
    object_handle
        .get_native_payload()?
        .get_property_handler()?
        .downcast_ref::<NativePropertyHandler>()
}

/// Per-request data of the extensions (a random generator's state, the
/// open streams, ...), one value per Rust type.
#[derive(Default)]
pub struct ExtensionStateMap {
    state_map: HashMap<TypeId, Box<dyn Any>>,
}

impl ExtensionStateMap {
    /// The extension's state of this type, made with `Default` the first
    /// time.
    pub fn get_state<StateType: Any + Default>(&mut self) -> &mut StateType {
        self.state_map
            .entry(TypeId::of::<StateType>())
            .or_insert_with(|| Box::new(StateType::default()))
            .downcast_mut::<StateType>()
            .expect("the state map is keyed by type")
    }

    /// Replaces the state of this type (the engine sets the request's
    /// [`sapi_request::SapiState`] this way before the script runs).
    pub fn insert_state<StateType: Any>(&mut self, new_state: StateType) {
        self.state_map
            .insert(TypeId::of::<StateType>(), Box::new(new_state));
    }
}

/// What a built-in function can ask of the engine while it runs.
pub trait NativeContext {
    /// How many arguments were passed (a variadic parameter's arguments
    /// count one each).
    fn get_argument_count(&self) -> usize;

    /// The value of parameter `parameter_index`, with its default when it
    /// wasn't passed; a by-reference parameter's current value. A
    /// variadic parameter is the array of its arguments.
    fn read_argument(&self, parameter_index: usize) -> PhpValue;

    /// Whether parameter `parameter_index` was passed.
    fn is_argument_passed(&self, parameter_index: usize) -> bool;

    /// An untyped parameter read as an `int`, as php-src's `zend_parse_parameters()`
    /// reads `l`: PHP's weak or strict conversion for the calling code,
    /// null deprecated as 0 in weak mode, and the `TypeError`
    /// "f(): Argument #N ($name) must be of type int, string given".
    fn coerce_int_argument(
        &mut self,
        parameter_index: usize,
        parameter_name: &str,
    ) -> Result<i64, NativeError>;

    /// Sets a by-reference parameter (`preg_match($p, $s, $matches)`).
    fn write_reference_argument(&mut self, parameter_index: usize, new_value: PhpValue);

    /// The reference a by-reference parameter is bound to, so a function
    /// can keep changing the caller's variable later (php-src keeps the
    /// zval of `xml_parse_into_struct()`'s `$values`); `None` when the
    /// argument isn't a reference.
    fn read_reference_argument(&self, _parameter_index: usize) -> Option<PhpReference> {
        None
    }

    /// Changes a by-reference parameter's value in place, so an array
    /// stored only there isn't copied (`next($array)`, `sort($array)`).
    fn update_reference_argument(
        &mut self,
        parameter_index: usize,
        update_value: &mut dyn FnMut(&mut PhpValue),
    );

    /// `$array[$value]`'s key: PHP's rules for floats, bools, null and
    /// numeric strings, with their deprecations and errors.
    fn convert_to_array_key(&mut self, key_value: &PhpValue) -> Result<ArrayKey, NativeError>;

    /// `$this`, for a method.
    fn get_this_object(&self) -> Option<ObjectHandle>;

    /// The class a static method was called on (`static::class`).
    fn get_called_class_name(&self) -> Option<PhpString>;

    /// The function's name as messages show it: `strlen` or
    /// `ArrayObject::count`.
    fn get_function_name(&self) -> String;

    /// Whether the calling code has `declare(strict_types=1)`.
    fn is_caller_strict(&self) -> bool;

    fn get_runtime_setting(&self) -> RuntimeSetting;

    /// Writes script output (through `ob_start()` buffers); false when
    /// the reader has gone away.
    fn write_output(&mut self, output_bytes: &[u8]) -> bool;

    /// [`NativeContext::write_output`], then the callback of an
    /// `ob_start()` buffer whose chunk the write filled runs at once,
    /// inside the call, as php-src's `PUTC()` runs it (`iptcembed()`); an
    /// exception it throws is kept for the function. Elsewhere it runs
    /// when the function returns.
    fn write_output_now(&mut self, output_bytes: &[u8]) -> bool {
        self.write_output(output_bytes)
    }

    /// Keeps an error a call returned, to throw when the built-in function
    /// returns, for code that carries on after it (php-src's `EG(exception)`
    /// left set): a stream operation whose user wrapper method threw just
    /// fails. Later calls into PHP code fail at once.
    fn keep_pending_error(&mut self, native_error: NativeError);

    /// Writes to the process's standard output past the output buffers
    /// (`STDOUT`, `php://stdout`); false when the reader has gone away.
    fn write_standard_output(&mut self, output_bytes: &[u8]) -> bool;

    /// Writes to the process's standard error (`STDERR`), after what
    /// went to standard output, so the two keep their order.
    fn write_standard_error(&mut self, error_bytes: &[u8]) -> bool;

    /// Sends what the engine holds of standard output to the system, so a
    /// child process that writes to the same descriptor (`proc_open()`,
    /// `system()`) comes after it, as with PHP's unbuffered output.
    fn flush_standard_output(&mut self) {}

    /// `opcache_compile_file()`: compiles a file (found as `include`
    /// finds it) into the server's unit cache without running it; false
    /// when it can't be read or compiled.
    fn compile_cached_file(&mut self, _file_path: &[u8]) -> bool {
        false
    }

    /// php-src's `php_output_end_all()`: flushes and closes every output
    /// buffer (`fastcgi_finish_request()`).
    fn end_output_buffers(&mut self) {}

    /// Where output first left the output buffers (file and line), for
    /// `headers_sent()`; `None` before any output.
    fn find_output_start(&self) -> Option<(String, u32)>;

    /// The file of the code that called the function (php-src's
    /// `zend_get_executed_filename()`), `None` outside of any code.
    fn get_executing_file(&self) -> Option<String> {
        None
    }

    /// The files the request ran, in the order they were first included,
    /// the main script first (`get_included_files()`).
    fn collect_included_files(&self) -> Vec<Vec<u8>> {
        Vec::new()
    }

    /// `$left <=> $right` with the engine, which runs `__toString()` for
    /// an object compared with a string at any depth; `None` when there
    /// is no engine (the runtime's rule applies, which can't).
    fn compare_with_engine(
        &mut self,
        _left_value: &PhpValue,
        _right_value: &PhpValue,
    ) -> Option<i32> {
        None
    }

    /// Reports a warning, notice or deprecation, exactly as written, at
    /// the line that called the function. An error handler that throws
    /// makes the function's own result be replaced by that exception.
    fn report_diagnostic(&mut self, diagnostic_level: DiagnosticLevel, diagnostic_message: String);

    /// Calls a PHP callable with these arguments.
    fn call_value(
        &mut self,
        callable_value: &PhpValue,
        argument_items: Vec<PhpValue>,
    ) -> NativeResult;

    /// Runs now the destructors of the objects the function released (by
    /// dropping their last handle), as php-src runs a destructor inside
    /// `zval_ptr_dtor()`: a built-in that frees values and then goes on
    /// calls this after each one, so the destructors see the state PHP's
    /// do. The default does nothing (they run after the function).
    fn run_released_destructors(&mut self) -> Result<(), NativeError> {
        Ok(())
    }

    /// Calls a method on an object.
    fn call_method(
        &mut self,
        object_handle: &ObjectHandle,
        method_name: &str,
        argument_items: Vec<PhpValue>,
    ) -> NativeResult;

    /// `$left + $right` (and the other arithmetic operators), with PHP's
    /// conversions, warnings and errors.
    fn apply_arithmetic(
        &mut self,
        arithmetic_operator: ArithmeticOperator,
        left_value: &PhpValue,
        right_value: &PhpValue,
    ) -> NativeResult;

    /// Whether a value can be called (`is_callable()`).
    fn check_callable(&mut self, callable_value: &PhpValue) -> bool;

    /// `(string)$value`, calling `__toString()` for an object.
    fn convert_to_string(&mut self, php_value: &PhpValue) -> Result<PhpString, NativeError>;

    /// `new $class_name(...$argument_items)`.
    fn create_object(
        &mut self,
        class_name: &str,
        argument_items: Vec<PhpValue>,
    ) -> Result<ObjectHandle, NativeError>;

    /// Sets an object's properties from an array, as php-src's
    /// `object_properties_load()` does for `__unserialize()`: a declared
    /// property gets its slot, any other key is a dynamic property ("Creation
    /// of dynamic property C::$x is deprecated").
    fn load_object_properties(
        &mut self,
        object_handle: &ObjectHandle,
        member_array: &PhpArray,
    ) -> Result<(), NativeError>;

    /// An object of the class (autoloaded if needed) with its default
    /// properties, without running its constructor.
    fn create_bare_object(&mut self, class_name: &str) -> Result<ObjectHandle, NativeError>;

    /// `unserialize()`'s check of a value for the declared property its
    /// key names (`name` or mangled), as php-src's
    /// `zend_verify_prop_assignable_by_ref()` does it in strict mode: the
    /// value to store, or "Cannot assign string to property C::$p of type
    /// int".
    fn check_unserialized_property(
        &mut self,
        _object_handle: &ObjectHandle,
        _property_key: &PhpString,
        property_value: PhpValue,
    ) -> Result<PhpValue, NativeError> {
        Ok(property_value)
    }

    /// The key `unserialize()` stores a property under, as php-src's
    /// `object_properties_load()` finds it: a plain name (as `__serialize()`
    /// and `get_object_vars()` give it) or a `\0*\0` name that names a
    /// declared protected or private property becomes that property's own
    /// key.
    fn find_unserialized_property_key(
        &mut self,
        _object_handle: &ObjectHandle,
        property_key: &PhpString,
    ) -> PhpString {
        property_key.clone()
    }

    /// Whether the object's class has a method of this name (any
    /// visibility).
    fn has_method(&mut self, object_handle: &ObjectHandle, method_name: &str) -> bool;

    /// Whether the object's method of this name is built in, not PHP code
    /// a subclass wrote (false when there is no such method): an
    /// internal class checks this where php-src checks for an override.
    fn is_internal_method(&mut self, object_handle: &ObjectHandle, method_name: &str) -> bool;

    /// php-src's `zend_replace_error_handling()`: with a class, a warning
    /// reported from now on (by this function or PHP code it calls)
    /// throws an exception of that class with the warning's message
    /// instead (`EH_THROW`); `None` reports warnings normally again.
    /// Returns the class set before, to restore it.
    fn replace_error_handling(&mut self, exception_class: Option<&str>) -> Option<String>;

    /// Whether PHP code may catch this error and carry on, as php-src's
    /// `spl_can_catch_exception()` asks before clearing an exception: true
    /// for an exception, false for `exit()` and fatal errors.
    fn is_catchable_error(&self, native_error: &NativeError) -> bool;

    /// The `Iterator` behind a `Traversable` object: an
    /// `IteratorAggregate`'s `getIterator()`, followed until it gives an
    /// `Iterator` (the object itself when it is one), with PHP's
    /// exception when `getIterator()` returns something else.
    fn resolve_iterator(
        &mut self,
        object_handle: &ObjectHandle,
    ) -> Result<ObjectHandle, NativeError>;

    /// A class constant or enum case (`Suit::Hearts`).
    fn read_class_constant(&mut self, class_name: &str, constant_name: &str) -> NativeResult;

    /// The properties `print_r()` and `var_dump()` show: `__debugInfo()`'s
    /// array, a closure's details, or the property table (keys mangled
    /// for protected and private properties).
    fn read_debug_properties(
        &mut self,
        object_handle: &ObjectHandle,
    ) -> Result<PhpArray, NativeError>;

    /// The properties `var_export()` and `json_encode()` show (php-src's
    /// `get_properties` handler): the class's own
    /// ([`NativePropertyHandler::collect_property_items`]), else the
    /// property table with the payload's entries.
    fn read_shown_properties(
        &mut self,
        object_handle: &ObjectHandle,
    ) -> Result<PhpArray, NativeError> {
        Ok(object_handle.get_shown_property_table())
    }

    /// Whether the class is an enum.
    fn is_enum_class(&mut self, class_name: &str) -> bool;

    /// Whether an object is an instance of a class or interface.
    fn is_instance_of(&self, object_handle: &ObjectHandle, class_name: &str) -> bool;

    /// The declared name of a class, autoloading it when `can_autoload`;
    /// `None` when there is no such class.
    fn find_class_name(&mut self, class_name: &str, can_autoload: bool) -> Option<PhpString>;

    /// A constant's value (`constant()`).
    fn read_constant(&mut self, constant_name: &str) -> Option<PhpValue>;

    /// An INI setting's value, `None` when no extension owns it.
    fn read_ini_value(&self, setting_name: &str) -> Option<PhpString>;

    /// Changes an INI setting; returns the old value, `None` when no
    /// extension owns it.
    fn write_ini_value(&mut self, setting_name: &str, new_value: &PhpString) -> Option<PhpString>;

    /// `ini_set()` from the function: the setting's checks run (their
    /// warnings name the function), then the value is stored; false when
    /// a check refuses it or no extension owns a setting a script may
    /// change (php-src's `zend_alter_ini_entry()`, as `session_name()`
    /// changes `session.name`).
    fn change_ini_value(&mut self, setting_name: &str, new_value: &PhpString) -> bool {
        self.write_ini_value(setting_name, new_value).is_some()
    }

    /// The line of the code that called the function (php-src's
    /// `zend_get_executed_lineno()`), 0 outside of any code.
    fn get_executing_line(&self) -> u32 {
        0
    }

    /// The global variable `$name` (php-src's `EG(symbol_table)`), `None`
    /// when it isn't set.
    fn read_global_variable(&mut self, _variable_name: &[u8]) -> Option<PhpValue> {
        None
    }

    /// Sets a variable of the code that called the function (php-src's
    /// `zend_set_local_var_str()`: the `http://` wrapper's
    /// `$http_response_header`). The default does nothing.
    fn write_caller_variable(&mut self, _variable_name: &[u8], _new_value: PhpValue) {}

    /// The global variable `$name` as a reference cell, made (null) when
    /// it isn't set, so the function can keep it and change it later as
    /// every scope sees it (the session extension keeps `$_SESSION` this
    /// way). `None` when the engine has no global scope.
    fn find_global_reference(&mut self, _variable_name: &[u8]) -> Option<PhpReference> {
        None
    }

    /// Defines (or, when it exists, changes) a global constant, as
    /// php-src's `REGISTER_STRINGL_CONSTANT()` does at run time (the
    /// session extension's `SID`); `deprecation_note` (since, message)
    /// makes reading it report "Constant X is deprecated since ...".
    fn define_constant(
        &mut self,
        _constant_name: &str,
        _constant_value: PhpValue,
        _deprecation_note: Option<(&str, &str)>,
    ) {
    }

    /// Runs `shutdown_handler` once when the request ends (php-src's
    /// `RSHUTDOWN`): after the shutdown functions, the destructors and
    /// the output buffers, as a function named "PHP Request Shutdown"
    /// running in no file (its warnings say "in Unknown on line 0").
    /// Registering the same handler again does nothing.
    fn register_request_shutdown(&mut self, _shutdown_handler: NativeHandler) {}

    /// Registers `callable_value` as a shutdown function under a name
    /// (php-src's `register_user_shutdown_function()`): registering the
    /// name again replaces the callable where it was.
    fn register_named_shutdown(&mut self, _entry_name: &str, _callable_value: PhpValue) {}

    /// Removes the shutdown function registered under a name (php-src's
    /// `remove_user_shutdown_function()`).
    fn remove_named_shutdown(&mut self, _entry_name: &str) {}

    /// The extensions' per-request data.
    fn get_extension_state(&mut self) -> &mut ExtensionStateMap;

    /// The engine's own view of the program, for reflection and
    /// introspection functions.
    fn get_engine_inspector(&mut self) -> &mut dyn EngineInspector;

    /// The file tree of this request: every file function reads and
    /// writes files through it, never through `std::fs`.
    fn get_file_access(&self) -> Rc<dyn FileAccess>;
}

/// An INI setting as `ini_get_all()` shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IniState {
    pub setting_name: String,
    /// The value at startup (php.ini and `-d`); `None` for no value.
    pub global_value: Option<PhpString>,
    /// The value now.
    pub local_value: Option<PhpString>,
    /// `INI_USER` (1), `INI_PERDIR` (2) and `INI_SYSTEM` (4) bits.
    pub access_level: i64,
}

/// Read access to the program's declared functions and classes.
pub trait EngineInspector {
    /// The names of the loaded extensions, in load order.
    fn collect_extension_names(&self) -> Vec<String>;

    /// The INI settings for `ini_get_all()`: all of them, or those of the
    /// extension whose lower-case name is `extension_name` (`core` means
    /// all, as in PHP); `None` when no such extension is loaded. Sorted
    /// by name, ignoring case.
    fn collect_ini_states(&self, extension_name: Option<&str>) -> Option<Vec<IniState>>;

    /// `ini_restore()`: a setting's startup value again.
    fn restore_ini_value(&mut self, setting_name: &str);

    /// `get_cfg_var()`: a setting's value in php.ini or `-d`.
    fn read_configured_value(&self, setting_name: &str) -> Option<PhpString>;

    /// The php.ini file read at startup, and the files read from the scan
    /// folder (`php_ini_loaded_file()`, `php_ini_scanned_files()`).
    fn read_ini_file_paths(&self) -> (Option<String>, Vec<String>);

    /// The parents, interfaces and traits of a declared class (not
    /// autoloaded); `None` when there is no such class.
    fn find_class_relation(&self, class_name: &str) -> Option<ClassRelation>;

    /// A declared class, autoloaded first when `can_autoload` (which can
    /// throw); `None` when there is no such class.
    fn describe_class(
        &mut self,
        class_name: &[u8],
        can_autoload: bool,
    ) -> Result<Option<ClassDescription>, NativeError>;

    /// A function, method or closure; `None` when there is none.
    fn describe_function(
        &mut self,
        function_target: &FunctionTarget,
    ) -> Option<FunctionDescription>;

    /// What a `Closure` object is bound to; `None` for another object.
    fn describe_closure(&mut self, closure_object: &ObjectHandle) -> Option<ClosureDescription>;

    /// A declared property (static ones too) of a class; `None` when the
    /// class has none of that name.
    fn describe_property(
        &mut self,
        class_name: &[u8],
        property_name: &[u8],
    ) -> Option<PropertyDescription>;

    /// A class constant or enum case; `None` when there is none.
    fn describe_constant(
        &mut self,
        class_name: &[u8],
        constant_name: &[u8],
    ) -> Option<ConstantDescription>;

    /// A parameter's default value, computed in its function's scope.
    fn evaluate_parameter_default(
        &mut self,
        function_target: &FunctionTarget,
        parameter_index: usize,
    ) -> NativeResult;

    /// A class constant's value, whatever its visibility.
    fn read_constant_value(&mut self, class_name: &[u8], constant_name: &[u8]) -> NativeResult;

    /// `$object->name` as code in `scope_class` reads it (so a private
    /// or protected property of that class can be read), through its
    /// hooks unless `bypass_hooks` (`getRawValue()`: the stored value).
    fn read_scoped_property(
        &mut self,
        object_handle: &ObjectHandle,
        scope_class: &[u8],
        property_name: &[u8],
        bypass_hooks: bool,
    ) -> NativeResult;

    /// `$object->name = $value` as code in `scope_class` writes it (type
    /// checks and readonly included), through its hooks unless
    /// `bypass_hooks` (`setRawValue()`).
    fn write_scoped_property(
        &mut self,
        object_handle: &ObjectHandle,
        scope_class: &[u8],
        property_name: &[u8],
        new_value: PhpValue,
        bypass_hooks: bool,
    ) -> Result<(), NativeError>;

    /// Whether the object's property has a value (a typed property
    /// starts without one; null is a value), as seen from `scope_class`.
    fn check_property_initialized(
        &mut self,
        object_handle: &ObjectHandle,
        scope_class: &[u8],
        property_name: &[u8],
    ) -> Result<bool, NativeError>;

    /// A static property's value, whatever its visibility.
    fn read_static_property(&mut self, class_name: &[u8], property_name: &[u8]) -> NativeResult;

    /// Sets a static property, whatever its visibility (its type is
    /// checked).
    fn write_static_property(
        &mut self,
        class_name: &[u8],
        property_name: &[u8],
        new_value: PhpValue,
    ) -> Result<(), NativeError>;

    /// Calls a function, method (whatever its visibility; `this_object`
    /// for an instance method) or closure, with the arguments of an array
    /// as `call_user_func_array()` takes them (string keys are named
    /// arguments).
    fn call_function_target(
        &mut self,
        function_target: &FunctionTarget,
        this_object: Option<ObjectHandle>,
        argument_array: &PhpArray,
    ) -> NativeResult;

    /// A `Closure` for a function or method (bound to `this_object` for an
    /// instance method).
    fn make_target_closure(
        &mut self,
        function_target: &FunctionTarget,
        this_object: Option<ObjectHandle>,
    ) -> NativeResult;

    /// An attribute's arguments, computed in its declaration's class scope:
    /// positional ones by position, named ones by name.
    fn evaluate_attribute_arguments(
        &mut self,
        attribute_description: &AttributeDescription,
    ) -> Result<PhpArray, NativeError>;

    /// Calls a function or method (as [`Self::call_function_target`]) as if
    /// from where an attribute is written: its file, line and
    /// `strict_types`, as php-src calls an attribute's constructor.
    fn call_from_attribute(
        &mut self,
        attribute_description: &AttributeDescription,
        function_target: &FunctionTarget,
        this_object: Option<ObjectHandle>,
        argument_array: &PhpArray,
    ) -> NativeResult;

    /// `ReflectionFunctionAbstract::getStaticVariables()`: a closure's
    /// `use` variables, then the `static` variables with their current
    /// values (null before the first call sets them).
    fn read_static_variables(&mut self, function_target: &FunctionTarget) -> PhpArray;

    /// A `Generator` object; `None` for another object.
    fn describe_generator(
        &mut self,
        generator_object: &ObjectHandle,
    ) -> Option<GeneratorDescription>;

    /// `ReflectionGenerator::getTrace()`: the generators of its `yield
    /// from` chain, innermost first, as `debug_backtrace()` lists frames
    /// (`DEBUG_BACKTRACE_PROVIDE_OBJECT` and `DEBUG_BACKTRACE_IGNORE_ARGS`
    /// in `trace_options`).
    fn read_generator_trace(
        &mut self,
        generator_object: &ObjectHandle,
        trace_options: i64,
    ) -> PhpArray;

    /// A `Fiber` object; `None` for another object.
    fn describe_fiber(&mut self, fiber_object: &ObjectHandle) -> Option<FiberDescription>;

    /// `ReflectionFiber::getTrace()`: the fiber's calls, innermost first.
    fn read_fiber_trace(&mut self, fiber_object: &ObjectHandle, trace_options: i64) -> PhpArray;

    /// A global constant by name (a leading `\` allowed); `None` when
    /// there is none.
    fn describe_global_constant(
        &mut self,
        constant_name: &[u8],
    ) -> Option<GlobalConstantDescription>;

    /// A loaded extension by name (any case); `None` when there is none.
    fn describe_extension(&mut self, extension_name: &str) -> Option<ExtensionDescription>;

    /// `ReflectionClass::newLazyGhost()` and `newLazyProxy()` (a new
    /// object, `existing_object` `None`), `resetAsLazyGhost()` and
    /// `resetAsLazyProxy()` (an existing one).
    fn make_lazy_object(
        &mut self,
        class_name: &[u8],
        existing_object: Option<&ObjectHandle>,
        lazy_kind: LazyKind,
        initializer_value: PhpValue,
        option_bits: i64,
    ) -> Result<ObjectHandle, NativeError>;

    /// Initializes a lazy object (if it isn't yet) and returns the object
    /// its properties live in: itself, or a proxy's instance.
    fn initialize_lazy_object(
        &mut self,
        object_handle: &ObjectHandle,
    ) -> Result<ObjectHandle, NativeError>;

    /// `markLazyObjectAsInitialized()`: the lazy properties get their
    /// defaults, without the initializer.
    fn mark_lazy_initialized(&mut self, object_handle: &ObjectHandle) -> ObjectHandle;

    /// Whether the object's property (declared in `class_name` or the
    /// object's class) is still lazy (`ReflectionProperty::isLazy()`).
    fn is_lazy_property(
        &mut self,
        object_handle: &ObjectHandle,
        class_name: &[u8],
        property_name: &[u8],
    ) -> bool;

    /// `skipLazyInitialization()` (`new_value` `None`: the default) and
    /// `setRawValueWithoutLazyInitialization()`: sets a lazy property
    /// without initializing the object.
    fn settle_lazy_property(
        &mut self,
        object_handle: &ObjectHandle,
        class_name: &[u8],
        property_name: &[u8],
        new_value: Option<PhpValue>,
    ) -> Result<(), NativeError>;

    /// `ReflectionClass::getDefaultProperties()`: static properties, then
    /// instance properties, with their declared defaults (a typed property
    /// without one is left out).
    fn read_default_properties(&mut self, class_name: &[u8]) -> Result<PhpArray, NativeError>;
}

/// What a class is related to, by declared name.
#[derive(Debug, Clone, Default)]
pub struct ClassRelation {
    /// Its parent, then the parent's parent, and so on
    /// (`class_parents()`).
    pub parent_name_items: Vec<PhpString>,
    /// Every interface it implements, in PHP's order
    /// (`class_implements()`).
    pub interface_name_items: Vec<PhpString>,
    /// The traits the class itself uses, in `use` order (`class_uses()`).
    pub trait_name_items: Vec<PhpString>,
}

/// Shortcuts on [`NativeContext`] that every extension uses.
pub trait NativeContextShortcut: NativeContext {
    /// The object whose properties to read: a lazy object initialized
    /// first (a proxy gives its instance), any other object itself.
    fn resolve_lazy_object(
        &mut self,
        object_handle: &ObjectHandle,
    ) -> Result<ObjectHandle, NativeError> {
        if !object_handle.is_lazy() {
            return Ok(object_handle.clone());
        }
        self.get_engine_inspector()
            .initialize_lazy_object(object_handle)
    }

    /// A warning prefixed with the function name, as PHP's
    /// `php_error_docref()` writes it: "strpos(): Offset not contained in
    /// string".
    fn report_warning(&mut self, warning_message: &str) {
        let function_name = self.get_function_name();
        self.report_diagnostic(
            DiagnosticLevel::Warning,
            format!("{function_name}(): {warning_message}"),
        );
    }

    fn report_notice(&mut self, notice_message: &str) {
        let function_name = self.get_function_name();
        self.report_diagnostic(
            DiagnosticLevel::Notice,
            format!("{function_name}(): {notice_message}"),
        );
    }

    fn report_deprecation(&mut self, deprecation_message: &str) {
        let function_name = self.get_function_name();
        self.report_diagnostic(
            DiagnosticLevel::Deprecated,
            format!("{function_name}(): {deprecation_message}"),
        );
    }

    /// A `ValueError` "func(): Argument #N ($name) must ...".
    fn create_argument_error(
        &self,
        class_name: &str,
        argument_number: usize,
        parameter_name: &str,
        error_text: &str,
    ) -> NativeError {
        NativeError::create_throw(
            class_name,
            format!(
                "{}(): Argument #{argument_number} (${parameter_name}) {error_text}",
                self.get_function_name()
            ),
        )
    }

    /// `$left <=> $right` (-1, 0 or 1), reporting what the comparison
    /// warns about.
    fn compare_values(&mut self, left_value: &PhpValue, right_value: &PhpValue) -> i32 {
        if let Some(compare_result) = self.compare_with_engine(left_value, right_value) {
            return compare_result;
        }
        let mut diagnostic_items = Vec::new();
        let compare_result = nphp_runtime::value_comparison::compare_value_pair(
            left_value,
            right_value,
            &self.get_runtime_setting(),
            &mut diagnostic_items,
        );
        self.report_diagnostic_items(diagnostic_items);
        compare_result
    }

    /// `$left == $right`.
    fn check_loose_equality(&mut self, left_value: &PhpValue, right_value: &PhpValue) -> bool {
        self.compare_values(left_value, right_value) == 0
    }

    /// `(int)$value`, reporting what the conversion warns about.
    fn convert_to_int(&mut self, php_value: &PhpValue) -> i64 {
        let mut diagnostic_items = Vec::new();
        let int_value = nphp_runtime::value_conversion::convert_to_int(
            &php_value.resolve_reference(),
            &mut diagnostic_items,
        );
        self.report_diagnostic_items(diagnostic_items);
        int_value
    }

    /// `(float)$value`.
    fn convert_to_float(&mut self, php_value: &PhpValue) -> f64 {
        let mut diagnostic_items = Vec::new();
        let float_value = nphp_runtime::value_conversion::convert_to_float(
            &php_value.resolve_reference(),
            &mut diagnostic_items,
        );
        self.report_diagnostic_items(diagnostic_items);
        float_value
    }

    /// `(bool)$value`.
    fn convert_to_bool(&mut self, php_value: &PhpValue) -> bool {
        let mut diagnostic_items = Vec::new();
        let bool_value = nphp_runtime::value_conversion::convert_to_bool(
            &php_value.resolve_reference(),
            &mut diagnostic_items,
        );
        self.report_diagnostic_items(diagnostic_items);
        bool_value
    }

    /// Reports diagnostics a runtime operation collected.
    fn report_diagnostic_items(&mut self, diagnostic_items: Vec<RuntimeDiagnostic>) {
        for runtime_diagnostic in diagnostic_items {
            self.report_diagnostic(
                runtime_diagnostic.diagnostic_level,
                runtime_diagnostic.diagnostic_message,
            );
        }
    }

    fn read_string_argument(&self, parameter_index: usize) -> PhpString {
        match self.read_argument(parameter_index) {
            PhpValue::String(string_value) => string_value,
            _ => PhpString::create_empty(),
        }
    }

    /// A `?string` parameter: `None` for null.
    fn read_optional_string_argument(&self, parameter_index: usize) -> Option<PhpString> {
        match self.read_argument(parameter_index) {
            PhpValue::String(string_value) => Some(string_value),
            _ => None,
        }
    }

    fn read_int_argument(&self, parameter_index: usize) -> i64 {
        match self.read_argument(parameter_index) {
            PhpValue::Int(int_value) => int_value,
            PhpValue::Bool(bool_value) => i64::from(bool_value),
            _ => 0,
        }
    }

    /// A `?int` parameter: `None` for null.
    fn read_optional_int_argument(&self, parameter_index: usize) -> Option<i64> {
        match self.read_argument(parameter_index) {
            PhpValue::Int(int_value) => Some(int_value),
            _ => None,
        }
    }

    fn read_float_argument(&self, parameter_index: usize) -> f64 {
        match self.read_argument(parameter_index) {
            PhpValue::Float(float_value) => float_value,
            PhpValue::Int(int_value) => int_value as f64,
            _ => 0.0,
        }
    }

    fn read_bool_argument(&self, parameter_index: usize) -> bool {
        matches!(self.read_argument(parameter_index), PhpValue::Bool(true))
    }

    fn read_array_argument(&self, parameter_index: usize) -> PhpArray {
        match self.read_argument(parameter_index) {
            PhpValue::Array(array_value) => array_value,
            _ => PhpArray::create_empty(),
        }
    }
}

impl<ContextType: NativeContext + ?Sized> NativeContextShortcut for ContextType {}

/// A PHP string value from bytes.
pub fn make_string_value(byte_slice: &[u8]) -> PhpValue {
    PhpValue::String(PhpString::from(byte_slice))
}

fn check_utf8_lead(source_byte: u8) -> bool {
    source_byte < 0x80 || (0xC2..=0xF4).contains(&source_byte)
}

fn check_utf8_trail(source_byte: u8) -> bool {
    (0x80..=0xBF).contains(&source_byte)
}

/// The UTF-8 character at `start_index` (code point and length), or the
/// number of bytes an invalid sequence covers, as php-src's
/// `php_next_utf8_char()` reads them.
pub fn read_utf8_char(source_bytes: &[u8], start_index: usize) -> Result<(u32, usize), usize> {
    let Some(&lead_byte) = source_bytes.get(start_index) else {
        return Err(1);
    };
    if lead_byte < 0x80 {
        return Ok((u32::from(lead_byte), 1));
    }
    let available_count = source_bytes.len() - start_index;
    let read_byte = |byte_offset: usize| {
        source_bytes
            .get(start_index + byte_offset)
            .copied()
            .unwrap_or(0)
    };
    if lead_byte < 0xC2 {
        return Err(1);
    }
    if lead_byte < 0xE0 {
        if available_count < 2 || !check_utf8_trail(read_byte(1)) {
            return Err(if available_count < 2 || check_utf8_lead(read_byte(1)) {
                1
            } else {
                2
            });
        }
        return Ok((
            (u32::from(lead_byte & 0x1F) << 6) | u32::from(read_byte(1) & 0x3F),
            2,
        ));
    }
    if lead_byte < 0xF0 {
        if available_count < 3 || !check_utf8_trail(read_byte(1)) || !check_utf8_trail(read_byte(2))
        {
            return Err(if available_count < 2 || check_utf8_lead(read_byte(1)) {
                1
            } else if available_count < 3 || check_utf8_lead(read_byte(2)) {
                2
            } else {
                3
            });
        }
        let code_point = (u32::from(lead_byte & 0x0F) << 12)
            | (u32::from(read_byte(1) & 0x3F) << 6)
            | u32::from(read_byte(2) & 0x3F);
        if code_point < 0x800 || (0xD800..=0xDFFF).contains(&code_point) {
            return Err(3);
        }
        return Ok((code_point, 3));
    }
    if lead_byte < 0xF5 {
        if available_count < 4
            || !check_utf8_trail(read_byte(1))
            || !check_utf8_trail(read_byte(2))
            || !check_utf8_trail(read_byte(3))
        {
            return Err(if available_count < 2 || check_utf8_lead(read_byte(1)) {
                1
            } else if available_count < 3 || check_utf8_lead(read_byte(2)) {
                2
            } else if available_count < 4 || check_utf8_lead(read_byte(3)) {
                3
            } else {
                4
            });
        }
        let code_point = (u32::from(lead_byte & 0x07) << 18)
            | (u32::from(read_byte(1) & 0x3F) << 12)
            | (u32::from(read_byte(2) & 0x3F) << 6)
            | u32::from(read_byte(3) & 0x3F);
        if !(0x10000..=0x10FFFF).contains(&code_point) {
            return Err(4);
        }
        return Ok((code_point, 4));
    }
    Err(1)
}
