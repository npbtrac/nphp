//! The built-in constants and functions the VM knows so far.
//!
//! The standard library is roadmap step 3. Until then, only what the
//! language itself and the tests need is here: core constants such as
//! `PHP_EOL` and `PHP_INT_MAX`, `var_dump()`, which nearly every php-src
//! test uses to show its results, and `count()`, which PHP compiles to
//! its own instruction.

use nphp_runtime::float_format::format_float;
use nphp_runtime::{
    ArrayKey, ObjectHandle, PhpArray, PhpString, PhpValue, RuntimeDiagnostic, RuntimeSetting,
};

/// The value of a built-in constant, by its exact (case-sensitive) name.
pub fn find_builtin_constant(constant_name: &[u8]) -> Option<PhpValue> {
    Some(match constant_name {
        b"PHP_EOL" => PhpValue::from("\n"),
        b"PHP_INT_MAX" => PhpValue::Int(i64::MAX),
        b"PHP_INT_MIN" => PhpValue::Int(i64::MIN),
        b"PHP_INT_SIZE" => PhpValue::Int(8),
        b"PHP_FLOAT_EPSILON" => PhpValue::Float(f64::EPSILON),
        b"PHP_FLOAT_MAX" => PhpValue::Float(f64::MAX),
        b"PHP_FLOAT_MIN" => PhpValue::Float(f64::MIN_POSITIVE),
        b"PHP_FLOAT_DIG" => PhpValue::Int(15),
        b"PHP_MAJOR_VERSION" => PhpValue::Int(8),
        b"PHP_MINOR_VERSION" => PhpValue::Int(5),
        b"PHP_OS" | b"PHP_OS_FAMILY" => PhpValue::from(if cfg!(target_os = "macos") {
            "Darwin"
        } else if cfg!(target_os = "windows") {
            "Windows"
        } else {
            "Linux"
        }),
        b"E_ERROR" => PhpValue::Int(1),
        b"E_WARNING" => PhpValue::Int(2),
        b"E_PARSE" => PhpValue::Int(4),
        b"E_NOTICE" => PhpValue::Int(8),
        b"E_CORE_ERROR" => PhpValue::Int(16),
        b"E_CORE_WARNING" => PhpValue::Int(32),
        b"E_COMPILE_ERROR" => PhpValue::Int(64),
        b"E_COMPILE_WARNING" => PhpValue::Int(128),
        b"E_USER_ERROR" => PhpValue::Int(256),
        b"E_USER_WARNING" => PhpValue::Int(512),
        b"E_USER_NOTICE" => PhpValue::Int(1024),
        b"E_RECOVERABLE_ERROR" => PhpValue::Int(4096),
        b"E_DEPRECATED" => PhpValue::Int(8192),
        b"E_USER_DEPRECATED" => PhpValue::Int(16384),
        b"E_ALL" => PhpValue::Int(30719),
        _ => return None,
    })
}

/// The built-in functions, by lowercase name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinFunction {
    VarDump,
    Count,
    /// An enum's `cases()`, `from()` and `tryFrom()` (methods, never
    /// found by name).
    EnumCases,
    EnumFrom,
    EnumTryFrom,
    /// The `Closure` class's methods.
    ClosureBind,
    ClosureBindTo,
    ClosureCall,
    ClosureFromCallable,
    ClosureInvoke,
    /// The methods of `Exception` and `Error`.
    ThrowableConstruct,
    ThrowableGetMessage,
    ThrowableGetCode,
    ThrowableGetPrevious,
    ThrowableGetFile,
    ThrowableGetLine,
    ThrowableGetTrace,
    ThrowableGetTraceAsString,
    ThrowableToString,
    /// `Exception::__clone()` (private, never reached: a throwable
    /// can't be cloned) and `__wakeup()`.
    ThrowableClone,
    ThrowableWakeup,
    /// `ErrorException`'s own methods.
    ErrorExceptionConstruct,
    ErrorExceptionGetSeverity,
    /// Errors, shutdown functions and output buffering.
    SetErrorHandler,
    RestoreErrorHandler,
    GetErrorHandler,
    SetExceptionHandler,
    RestoreExceptionHandler,
    GetExceptionHandler,
    TriggerError,
    ErrorReporting,
    ErrorGetLast,
    ErrorClearLast,
    RegisterShutdownFunction,
    ObStart,
    ObGetContents,
    ObGetLength,
    ObGetLevel,
    ObGetClean,
    ObGetFlush,
    ObEndClean,
    ObEndFlush,
    ObClean,
    ObFlush,
    Flush,
    ObImplicitFlush,
    HeaderRegisterCallback,
    ObListHandlers,
    ObGetStatus,
    IniGet,
    IniSet,
    /// `Generator`'s methods.
    GeneratorCurrent,
    GeneratorKey,
    GeneratorNext,
    GeneratorValid,
    GeneratorRewind,
    GeneratorSend,
    GeneratorThrow,
    GeneratorGetReturn,
    /// The engine's functions for dynamic code.
    Compact,
    Extract,
    GetDefinedVars,
    FuncGetArgs,
    FuncNumArgs,
    FuncGetArg,
    CallUserFunc,
    CallUserFuncArray,
    IsCallable,
    FunctionExists,
    ClassExists,
    InterfaceExists,
    TraitExists,
    EnumExists,
    MethodExists,
    PropertyExists,
    GetClass,
    GetParentClass,
    GetCalledClass,
    IsA,
    IsSubclassOf,
    GetObjectVars,
    GetClassMethods,
    GetClassVars,
    ClassAlias,
    Define,
    Defined,
    Constant,
    DebugBacktrace,
    DebugPrintBacktrace,
    GetType,
    GetDebugType,
    GcCollectCycles,
    GcEnable,
    GcDisable,
    GcEnabled,
    SplAutoloadRegister,
    SplAutoloadUnregister,
    SplAutoloadFunctions,
    SplAutoloadCall,
    /// What the request has declared so far.
    GetDeclaredClasses,
    GetDeclaredInterfaces,
    GetDeclaredTraits,
    GetDefinedFunctions,
    GetDefinedConstants,
    /// `Fiber`'s methods.
    FiberConstruct,
    FiberStart,
    FiberResume,
    FiberThrow,
    FiberGetReturn,
    FiberIsStarted,
    FiberIsSuspended,
    FiberIsRunning,
    FiberIsTerminated,
    FiberSuspend,
    FiberGetCurrent,
}

pub fn find_builtin_function(lower_name: &[u8]) -> Option<BuiltinFunction> {
    match lower_name {
        b"var_dump" => Some(BuiltinFunction::VarDump),
        b"count" | b"sizeof" => Some(BuiltinFunction::Count),
        b"set_error_handler" => Some(BuiltinFunction::SetErrorHandler),
        b"restore_error_handler" => Some(BuiltinFunction::RestoreErrorHandler),
        b"get_error_handler" => Some(BuiltinFunction::GetErrorHandler),
        b"set_exception_handler" => Some(BuiltinFunction::SetExceptionHandler),
        b"restore_exception_handler" => Some(BuiltinFunction::RestoreExceptionHandler),
        b"get_exception_handler" => Some(BuiltinFunction::GetExceptionHandler),
        b"trigger_error" | b"user_error" => Some(BuiltinFunction::TriggerError),
        b"error_reporting" => Some(BuiltinFunction::ErrorReporting),
        b"error_get_last" => Some(BuiltinFunction::ErrorGetLast),
        b"error_clear_last" => Some(BuiltinFunction::ErrorClearLast),
        b"register_shutdown_function" => Some(BuiltinFunction::RegisterShutdownFunction),
        b"ob_start" => Some(BuiltinFunction::ObStart),
        b"ob_get_contents" => Some(BuiltinFunction::ObGetContents),
        b"ob_get_length" => Some(BuiltinFunction::ObGetLength),
        b"ob_get_level" => Some(BuiltinFunction::ObGetLevel),
        b"ob_get_clean" => Some(BuiltinFunction::ObGetClean),
        b"ob_get_flush" => Some(BuiltinFunction::ObGetFlush),
        b"ob_end_clean" => Some(BuiltinFunction::ObEndClean),
        b"ob_end_flush" => Some(BuiltinFunction::ObEndFlush),
        b"ob_clean" => Some(BuiltinFunction::ObClean),
        b"ob_flush" => Some(BuiltinFunction::ObFlush),
        b"flush" => Some(BuiltinFunction::Flush),
        b"ob_implicit_flush" => Some(BuiltinFunction::ObImplicitFlush),
        b"header_register_callback" => Some(BuiltinFunction::HeaderRegisterCallback),
        b"ob_list_handlers" => Some(BuiltinFunction::ObListHandlers),
        b"ob_get_status" => Some(BuiltinFunction::ObGetStatus),
        b"ini_get" => Some(BuiltinFunction::IniGet),
        b"compact" => Some(BuiltinFunction::Compact),
        b"extract" => Some(BuiltinFunction::Extract),
        b"get_defined_vars" => Some(BuiltinFunction::GetDefinedVars),
        b"func_get_args" => Some(BuiltinFunction::FuncGetArgs),
        b"func_num_args" => Some(BuiltinFunction::FuncNumArgs),
        b"func_get_arg" => Some(BuiltinFunction::FuncGetArg),
        b"call_user_func" => Some(BuiltinFunction::CallUserFunc),
        b"call_user_func_array" => Some(BuiltinFunction::CallUserFuncArray),
        b"is_callable" => Some(BuiltinFunction::IsCallable),
        b"function_exists" => Some(BuiltinFunction::FunctionExists),
        b"class_exists" => Some(BuiltinFunction::ClassExists),
        b"interface_exists" => Some(BuiltinFunction::InterfaceExists),
        b"trait_exists" => Some(BuiltinFunction::TraitExists),
        b"enum_exists" => Some(BuiltinFunction::EnumExists),
        b"method_exists" => Some(BuiltinFunction::MethodExists),
        b"property_exists" => Some(BuiltinFunction::PropertyExists),
        b"get_class" => Some(BuiltinFunction::GetClass),
        b"get_parent_class" => Some(BuiltinFunction::GetParentClass),
        b"get_called_class" => Some(BuiltinFunction::GetCalledClass),
        b"is_a" => Some(BuiltinFunction::IsA),
        b"is_subclass_of" => Some(BuiltinFunction::IsSubclassOf),
        b"get_object_vars" => Some(BuiltinFunction::GetObjectVars),
        b"get_class_methods" => Some(BuiltinFunction::GetClassMethods),
        b"get_class_vars" => Some(BuiltinFunction::GetClassVars),
        b"class_alias" => Some(BuiltinFunction::ClassAlias),
        b"define" => Some(BuiltinFunction::Define),
        b"defined" => Some(BuiltinFunction::Defined),
        b"constant" => Some(BuiltinFunction::Constant),
        b"debug_backtrace" => Some(BuiltinFunction::DebugBacktrace),
        b"debug_print_backtrace" => Some(BuiltinFunction::DebugPrintBacktrace),
        b"gettype" => Some(BuiltinFunction::GetType),
        b"get_debug_type" => Some(BuiltinFunction::GetDebugType),
        b"gc_collect_cycles" => Some(BuiltinFunction::GcCollectCycles),
        b"gc_enable" => Some(BuiltinFunction::GcEnable),
        b"gc_disable" => Some(BuiltinFunction::GcDisable),
        b"gc_enabled" => Some(BuiltinFunction::GcEnabled),
        b"spl_autoload_register" => Some(BuiltinFunction::SplAutoloadRegister),
        b"spl_autoload_unregister" => Some(BuiltinFunction::SplAutoloadUnregister),
        b"spl_autoload_functions" => Some(BuiltinFunction::SplAutoloadFunctions),
        b"spl_autoload_call" => Some(BuiltinFunction::SplAutoloadCall),
        b"get_declared_classes" => Some(BuiltinFunction::GetDeclaredClasses),
        b"get_declared_interfaces" => Some(BuiltinFunction::GetDeclaredInterfaces),
        b"get_declared_traits" => Some(BuiltinFunction::GetDeclaredTraits),
        b"get_defined_functions" => Some(BuiltinFunction::GetDefinedFunctions),
        b"get_defined_constants" => Some(BuiltinFunction::GetDefinedConstants),
        b"ini_set" | b"ini_alter" => Some(BuiltinFunction::IniSet),
        _ => None,
    }
}

/// `var_dump()` output for one value, with a final newline.
/// What `var_dump` shows for an object whose class shows something else
/// than its properties (a closure); `None` for an ordinary object.
pub type ObjectDescriber<'describer> = dyn Fn(&ObjectHandle) -> Option<PhpArray> + 'describer;

/// The declared type of an object's uninitialized typed property (its
/// table key), which `var_dump` shows as `uninitialized(int)`.
pub type PropertyTypeDescriber<'describer> =
    dyn Fn(&ObjectHandle, &PhpString) -> String + 'describer;

pub fn format_var_dump(
    php_value: &PhpValue,
    runtime_setting: &RuntimeSetting,
    describe_object: &ObjectDescriber<'_>,
    describe_property_type: &PropertyTypeDescriber<'_>,
) -> Vec<u8> {
    let mut output_byte_items = Vec::new();
    let mut visiting_array_items = Vec::new();
    let mut visiting_object_items = Vec::new();
    append_var_dump(
        php_value,
        &DumpContext {
            runtime_setting,
            describe_object,
            describe_property_type,
        },
        0,
        &mut visiting_array_items,
        &mut visiting_object_items,
        &mut output_byte_items,
    );
    output_byte_items
}

/// What every level of a `var_dump` needs.
struct DumpContext<'dump> {
    runtime_setting: &'dump RuntimeSetting,
    describe_object: &'dump ObjectDescriber<'dump>,
    describe_property_type: &'dump PropertyTypeDescriber<'dump>,
}

/// Appends one value, indented by `indent_width`. `visiting_array_items`
/// and `visiting_object_items` hold the arrays and objects being printed,
/// so one that contains itself prints `*RECURSION*` instead of looping
/// forever.
fn append_var_dump(
    php_value: &PhpValue,
    dump_context: &DumpContext<'_>,
    indent_width: usize,
    visiting_array_items: &mut Vec<usize>,
    visiting_object_items: &mut Vec<u32>,
    output_byte_items: &mut Vec<u8>,
) {
    let indent_text = " ".repeat(indent_width);
    output_byte_items.extend_from_slice(indent_text.as_bytes());
    match php_value {
        PhpValue::Null => output_byte_items.extend_from_slice(b"NULL\n"),
        // Printed by the object's own branch.
        PhpValue::Uninitialized => output_byte_items.extend_from_slice(b"NULL\n"),
        PhpValue::Bool(bool_value) => {
            output_byte_items.extend_from_slice(format!("bool({bool_value})\n").as_bytes())
        }
        PhpValue::Int(int_value) => {
            output_byte_items.extend_from_slice(format!("int({int_value})\n").as_bytes())
        }
        PhpValue::Float(float_value) => output_byte_items.extend_from_slice(
            format!(
                "float({})\n",
                format_float(
                    *float_value,
                    dump_context.runtime_setting.serialize_precision
                )
            )
            .as_bytes(),
        ),
        PhpValue::String(string_value) => append_dumped_string(string_value, output_byte_items),
        PhpValue::Resource(resource_handle) => output_byte_items.extend_from_slice(
            format!(
                "resource({}) of type ({})\n",
                resource_handle.get_resource_id(),
                resource_handle.get_type_name()
            )
            .as_bytes(),
        ),
        PhpValue::Array(array_value)
            if visiting_array_items.contains(&array_value.get_storage_id()) =>
        {
            output_byte_items.extend_from_slice(b"*RECURSION*\n");
        }
        PhpValue::Array(array_value) => {
            visiting_array_items.push(array_value.get_storage_id());
            output_byte_items
                .extend_from_slice(format!("array({}) {{\n", array_value.get_length()).as_bytes());
            for (array_key, element_value) in array_value.iterate_entry_items() {
                output_byte_items.extend_from_slice(indent_text.as_bytes());
                match array_key {
                    ArrayKey::Int(int_key) => {
                        output_byte_items.extend_from_slice(format!("  [{int_key}]=>\n").as_bytes())
                    }
                    ArrayKey::String(string_key) => {
                        output_byte_items.extend_from_slice(b"  [\"");
                        output_byte_items.extend_from_slice(string_key.get_byte_slice());
                        output_byte_items.extend_from_slice(b"\"]=>\n");
                    }
                }
                append_var_dump(
                    element_value,
                    dump_context,
                    indent_width + 2,
                    visiting_array_items,
                    visiting_object_items,
                    output_byte_items,
                );
            }
            output_byte_items.extend_from_slice(indent_text.as_bytes());
            output_byte_items.extend_from_slice(b"}\n");
            visiting_array_items.pop();
        }
        PhpValue::Object(object_handle)
            if visiting_object_items.contains(&object_handle.get_object_id()) =>
        {
            output_byte_items.extend_from_slice(b"*RECURSION*\n");
        }
        PhpValue::Object(object_handle) if object_handle.is_uncomparable() => {
            // An enum case.
            let case_name = object_handle
                .read_property(&PhpString::from("name"))
                .unwrap_or_default();
            output_byte_items.extend_from_slice(
                format!(
                    "enum({}::{})\n",
                    object_handle.get_display_class_name(),
                    match case_name {
                        PhpValue::String(case_name) => case_name.convert_to_lossy_text(),
                        _ => String::new(),
                    }
                )
                .as_bytes(),
            );
        }
        PhpValue::Object(object_handle) => {
            let described_table = (dump_context.describe_object)(object_handle);
            // A described object (`__debugInfo()`), or one whose class
            // shows elements (`SplFixedArray`), shows integer keys as
            // `[0]`, like an array; a property named "0" stays `["0"]`.
            let is_described = described_table.is_some()
                || object_handle
                    .get_native_payload()
                    .is_some_and(|native_payload| {
                        !native_payload.collect_shown_element_items().is_empty()
                    });
            let lazy_state = object_handle.get_lazy_state();
            let property_table = described_table.unwrap_or_else(|| match &lazy_state {
                // An initialized proxy shows its instance.
                Some(nphp_runtime::LazyState::InitializedProxy(instance_object)) => {
                    let mut proxy_table = PhpArray::create_empty();
                    proxy_table.set_value(
                        ArrayKey::String(PhpString::from("instance")),
                        PhpValue::Object(instance_object.clone()),
                    );
                    proxy_table
                }
                _ => object_handle.get_shown_property_table(),
            });
            let lazy_prefix = match &lazy_state {
                Some(nphp_runtime::LazyState::Uninitialized {
                    lazy_kind: nphp_runtime::LazyKind::LazyGhost,
                    ..
                }) => "lazy ghost ",
                Some(_) => "lazy proxy ",
                None => "",
            };
            output_byte_items.extend_from_slice(
                format!(
                    "{lazy_prefix}object({})#{} ({}) {{\n",
                    object_handle.get_display_class_name(),
                    object_handle.get_object_id(),
                    property_table
                        .iterate_entry_items()
                        .filter(|(_, property_value)| {
                            !matches!(property_value, PhpValue::Uninitialized)
                        })
                        .count()
                )
                .as_bytes(),
            );
            visiting_object_items.push(object_handle.get_object_id());
            for (property_key, property_value) in property_table.iterate_entry_items() {
                let property_type_text = match (property_value, &property_key) {
                    (PhpValue::Uninitialized, ArrayKey::String(property_key)) => {
                        (dump_context.describe_property_type)(object_handle, property_key)
                    }
                    _ => String::new(),
                };
                // A lazy object's untyped property isn't shown.
                if matches!(property_value, PhpValue::Uninitialized)
                    && property_type_text.is_empty()
                {
                    continue;
                }
                output_byte_items.extend_from_slice(indent_text.as_bytes());
                output_byte_items.extend_from_slice(b"  [");
                match (&property_key, is_described) {
                    (ArrayKey::Int(int_key), true) => {
                        output_byte_items.extend_from_slice(int_key.to_string().as_bytes());
                    }
                    _ => append_property_label(&property_key, output_byte_items),
                }
                output_byte_items.extend_from_slice(b"]=>\n");
                if matches!(property_value, PhpValue::Uninitialized) {
                    output_byte_items.extend_from_slice(indent_text.as_bytes());
                    output_byte_items.extend_from_slice(
                        format!("  uninitialized({property_type_text})\n").as_bytes(),
                    );
                    continue;
                }
                append_var_dump(
                    property_value,
                    dump_context,
                    indent_width + 2,
                    visiting_array_items,
                    visiting_object_items,
                    output_byte_items,
                );
            }
            visiting_object_items.pop();
            output_byte_items.extend_from_slice(indent_text.as_bytes());
            output_byte_items.extend_from_slice(b"}\n");
        }
        PhpValue::Reference(php_reference) => {
            output_byte_items.truncate(output_byte_items.len() - indent_width);
            let inner_value = php_reference.get_value();
            let is_recursion = match &inner_value {
                PhpValue::Array(inner_array) => {
                    visiting_array_items.contains(&inner_array.get_storage_id())
                }
                PhpValue::Object(inner_object) => {
                    visiting_object_items.contains(&inner_object.get_object_id())
                }
                _ => false,
            };
            if is_recursion {
                output_byte_items.extend_from_slice(indent_text.as_bytes());
                output_byte_items.extend_from_slice(b"*RECURSION*\n");
            } else if php_reference.get_binding_count() > 1 {
                // An element that is a reference shared with another
                // variable is marked `&`, as PHP does.
                let mut inner_byte_items = Vec::new();
                append_var_dump(
                    &inner_value,
                    dump_context,
                    indent_width,
                    visiting_array_items,
                    visiting_object_items,
                    &mut inner_byte_items,
                );
                output_byte_items.extend_from_slice(indent_text.as_bytes());
                output_byte_items.push(b'&');
                output_byte_items.extend_from_slice(&inner_byte_items[indent_width..]);
            } else {
                append_var_dump(
                    &inner_value,
                    dump_context,
                    indent_width,
                    visiting_array_items,
                    visiting_object_items,
                    output_byte_items,
                );
            }
        }
    }
}

/// A property's label in `var_dump`: `"name"`, `"name":protected` or
/// `"name":"Class":private`, from its key in the property table.
fn append_property_label(property_key: &ArrayKey, output_byte_items: &mut Vec<u8>) {
    let key_bytes = match property_key {
        ArrayKey::Int(int_key) => {
            output_byte_items.extend_from_slice(format!("\"{int_key}\"").as_bytes());
            return;
        }
        ArrayKey::String(string_key) => string_key.get_byte_slice(),
    };
    if let Some(mangled_rest) = key_bytes.strip_prefix(b"\0")
        && let Some(split_index) = mangled_rest.iter().rposition(|key_byte| *key_byte == 0)
    {
        let (class_part, name_part) = (
            &mangled_rest[..split_index],
            &mangled_rest[split_index + 1..],
        );
        output_byte_items.push(b'"');
        output_byte_items.extend_from_slice(name_part);
        output_byte_items.push(b'"');
        if class_part == b"*" {
            output_byte_items.extend_from_slice(b":protected");
        } else {
            // An anonymous class's name stops at its NUL byte.
            let display_end = class_part
                .iter()
                .position(|key_byte| *key_byte == 0)
                .unwrap_or(class_part.len());
            output_byte_items.extend_from_slice(b":\"");
            output_byte_items.extend_from_slice(&class_part[..display_end]);
            output_byte_items.extend_from_slice(b"\":private");
        }
        return;
    }
    output_byte_items.push(b'"');
    output_byte_items.extend_from_slice(key_bytes);
    output_byte_items.push(b'"');
}

fn append_dumped_string(string_value: &PhpString, output_byte_items: &mut Vec<u8>) {
    output_byte_items
        .extend_from_slice(format!("string({}) \"", string_value.get_length()).as_bytes());
    output_byte_items.extend_from_slice(string_value.get_byte_slice());
    output_byte_items.extend_from_slice(b"\"\n");
}

/// `count($value)`, or `count($value, COUNT_RECURSIVE)` when
/// `is_recursive`; `None` for a value that isn't an array. An array that
/// contains itself warns "count(): Recursion detected" and isn't counted
/// again.
pub fn count_array_elements(
    php_value: &PhpValue,
    is_recursive: bool,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> Option<i64> {
    let PhpValue::Array(array_value) = php_value.resolve_reference() else {
        return None;
    };
    let mut visiting_array_items = Vec::new();
    Some(count_nested_elements(
        &array_value,
        is_recursive,
        &mut visiting_array_items,
        diagnostic_items,
    ))
}

fn count_nested_elements(
    array_value: &PhpArray,
    is_recursive: bool,
    visiting_array_items: &mut Vec<usize>,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> i64 {
    let mut element_count = array_value.get_length() as i64;
    if !is_recursive {
        return element_count;
    }
    visiting_array_items.push(array_value.get_storage_id());
    for (_, element_value) in array_value.iterate_entry_items() {
        if let PhpValue::Array(inner_array) = element_value.resolve_reference() {
            if visiting_array_items.contains(&inner_array.get_storage_id()) {
                diagnostic_items.push(RuntimeDiagnostic::create_warning(
                    "count(): Recursion detected",
                ));
                continue;
            }
            element_count +=
                count_nested_elements(&inner_array, true, visiting_array_items, diagnostic_items);
        }
    }
    visiting_array_items.pop();
    element_count
}
