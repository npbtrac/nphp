//! PHP's `Core` extension: the functions and classes php-src's engine
//! defines itself. nphp's engine runs the ones that need its internals
//! (`func_get_args()`, `class_exists()`, ...); this crate has the rest.
//! The declarations are in `core.stub.php`, generated without the classes
//! the engine declares itself (see `tools/generate_extension_stub.php`).

use nphp_ext_api::{
    ArrayKey, ExtensionModule, IniEntry, InternalIteratorPayload, IterationCursor, NativeContext,
    NativeContextShortcut, NativeError, NativeHandler, NativeResult, PhpArray, PhpString, PhpValue,
    read_internal_iterator,
};

mod weak_reference;

/// The `Core` extension.
pub static CORE_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "Core",
    extension_version: "8.5.13",
    stub_source: include_str!("core.stub.php"),
    function_items: CORE_FUNCTION_ITEMS,
    method_items: CORE_METHOD_ITEMS,
    class_items: weak_reference::WEAK_CLASS_ITEMS,
    constant_items: None,
    ini_items: CORE_INI_ITEMS,
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// php-src's stack limit settings (`zend.c`), read by
/// [`nphp_ext_api::check_stack_limit`], and the character set settings
/// of `main.c`, which mbstring follows (`php_get_internal_encoding()`).
const CORE_INI_ITEMS: &[IniEntry] = &[
    IniEntry {
        setting_name: "zend.max_allowed_stack_size",
        default_value: "0",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "zend.reserved_stack_size",
        default_value: "0",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "default_charset",
        default_value: "UTF-8",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "internal_encoding",
        default_value: "",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "input_encoding",
        default_value: "",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "output_encoding",
        default_value: "",
        check_value: None,
        setting_deprecation: None,
    },
];

const CORE_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("strlen", run_strlen),
    ("get_included_files", run_get_included_files),
    ("get_required_files", run_get_included_files),
    ("strcmp", run_strcmp),
    ("strncmp", run_strncmp),
    ("strcasecmp", run_strcasecmp),
    ("strncasecmp", run_strncasecmp),
    ("zend_version", run_zend_version),
    ("get_resource_type", run_get_resource_type),
    ("get_resource_id", run_get_resource_id),
    ("get_resources", run_get_resources),
    ("gc_mem_caches", run_gc_mem_caches),
    ("gc_status", run_gc_status),
    ("extension_loaded", run_extension_loaded),
    ("get_loaded_extensions", run_get_loaded_extensions),
    ("get_extension_funcs", run_get_extension_funcs),
];

const CORE_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    (
        "SensitiveParameterValue",
        "__construct",
        run_sensitive_construct,
    ),
    (
        "SensitiveParameterValue",
        "getValue",
        run_sensitive_get_value,
    ),
    (
        "SensitiveParameterValue",
        "__debugInfo",
        run_sensitive_debug_info,
    ),
    ("Attribute", "__construct", run_attribute_construct),
    ("Deprecated", "__construct", run_deprecated_construct),
    ("NoDiscard", "__construct", run_no_discard_construct),
    ("ReturnTypeWillChange", "__construct", run_marker_construct),
    (
        "AllowDynamicProperties",
        "__construct",
        run_marker_construct,
    ),
    ("SensitiveParameter", "__construct", run_marker_construct),
    ("Override", "__construct", run_marker_construct),
    (
        "DelayedTargetValidation",
        "__construct",
        run_marker_construct,
    ),
    ("InternalIterator", "current", run_internal_iterator_current),
    ("InternalIterator", "key", run_internal_iterator_key),
    ("InternalIterator", "next", run_internal_iterator_next),
    ("InternalIterator", "valid", run_internal_iterator_valid),
    ("InternalIterator", "rewind", run_internal_iterator_rewind),
    (
        "WeakReference",
        "__construct",
        weak_reference::run_weak_reference_construct,
    ),
    (
        "WeakReference",
        "create",
        weak_reference::run_weak_reference_create,
    ),
    (
        "WeakReference",
        "get",
        weak_reference::run_weak_reference_get,
    ),
    (
        "WeakMap",
        "offsetGet",
        weak_reference::run_weak_map_offset_get,
    ),
    (
        "WeakMap",
        "offsetSet",
        weak_reference::run_weak_map_offset_set,
    ),
    (
        "WeakMap",
        "offsetExists",
        weak_reference::run_weak_map_offset_exists,
    ),
    (
        "WeakMap",
        "offsetUnset",
        weak_reference::run_weak_map_offset_unset,
    ),
    ("WeakMap", "count", weak_reference::run_weak_map_count),
    (
        "WeakMap",
        "getIterator",
        weak_reference::run_weak_map_get_iterator,
    ),
];

/// Sets public properties of `$this` from the arguments, in order (the
/// built-in attribute classes' constructors).
fn store_this_arguments(
    native_context: &mut dyn NativeContext,
    property_name_items: &[&str],
) -> NativeResult {
    if let Some(this_object) = native_context.get_this_object() {
        for (parameter_index, property_name) in property_name_items.iter().enumerate() {
            let argument_value = native_context.read_argument(parameter_index);
            this_object.write_property(PhpString::from(*property_name), argument_value);
        }
    }
    Ok(PhpValue::Null)
}

/// `Attribute::__construct(int $flags = Attribute::TARGET_ALL)`
fn run_attribute_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    store_this_arguments(native_context, &["flags"])
}

/// `Deprecated::__construct(?string $message = null, ?string $since =
/// null)`
fn run_deprecated_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    store_this_arguments(native_context, &["message", "since"])
}

/// `NoDiscard::__construct(?string $message = null)`
fn run_no_discard_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    store_this_arguments(native_context, &["message"])
}

/// The constructor of an attribute class without arguments (`Override`,
/// `SensitiveParameter`, ...).
fn run_marker_construct(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Null)
}

/// Runs a step on `$this`'s cursor (see [`nphp_ext_api::IterationCursor`]).
fn run_internal_iterator_step(
    native_context: &mut dyn NativeContext,
    is_rewind_step: bool,
    cursor_step: impl FnOnce(&mut dyn IterationCursor, &mut dyn NativeContext) -> NativeResult,
) -> NativeResult {
    let this_payload = native_context
        .get_this_object()
        .and_then(|this_object| read_internal_iterator(&this_object))
        .ok_or_else(|| {
            NativeError::create_throw(
                "Error",
                "The InternalIterator object has not been properly initialized",
            )
        })?;
    let iterator_payload = this_payload
        .as_any()
        .downcast_ref::<InternalIteratorPayload>()
        .expect("read_internal_iterator keeps only InternalIterator payloads");
    iterator_payload.run_cursor_step(native_context, is_rewind_step, cursor_step)
}

/// `InternalIterator::current()`.
fn run_internal_iterator_current(native_context: &mut dyn NativeContext) -> NativeResult {
    run_internal_iterator_step(native_context, false, |iteration_cursor, native_context| {
        iteration_cursor.read_cursor_value(native_context)
    })
}

/// `InternalIterator::key()`.
fn run_internal_iterator_key(native_context: &mut dyn NativeContext) -> NativeResult {
    run_internal_iterator_step(native_context, false, |iteration_cursor, native_context| {
        iteration_cursor.read_cursor_key(native_context)
    })
}

/// `InternalIterator::next()`.
fn run_internal_iterator_next(native_context: &mut dyn NativeContext) -> NativeResult {
    run_internal_iterator_step(native_context, false, |iteration_cursor, native_context| {
        iteration_cursor.move_cursor_forward(native_context)?;
        Ok(PhpValue::Null)
    })
}

/// `InternalIterator::valid()`.
fn run_internal_iterator_valid(native_context: &mut dyn NativeContext) -> NativeResult {
    run_internal_iterator_step(native_context, false, |iteration_cursor, native_context| {
        Ok(PhpValue::Bool(
            iteration_cursor.is_cursor_valid(native_context)?,
        ))
    })
}

/// `InternalIterator::rewind()`.
fn run_internal_iterator_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    run_internal_iterator_step(native_context, true, |_, _| Ok(PhpValue::Null))
}

/// The table key of `SensitiveParameterValue`'s private `$value`.
const SENSITIVE_VALUE_KEY: &str = "\0SensitiveParameterValue\0value";

fn run_sensitive_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let held_value = native_context.read_argument(0);
    if let Some(this_object) = native_context.get_this_object() {
        this_object.write_property(PhpString::from(SENSITIVE_VALUE_KEY), held_value);
    }
    Ok(PhpValue::Null)
}

fn run_sensitive_get_value(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(native_context
        .get_this_object()
        .and_then(|this_object| this_object.read_property(&PhpString::from(SENSITIVE_VALUE_KEY)))
        .unwrap_or_default())
}

/// `var_dump()` shows no value.
fn run_sensitive_debug_info(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Array(PhpArray::create_empty()))
}

fn run_strlen(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(
        native_context.read_string_argument(0).get_length() as i64,
    ))
}

/// `strcmp()` and friends: -1, 0 or 1 since PHP 8.2.
fn compare_strings(
    native_context: &mut dyn NativeContext,
    ignore_case: bool,
    has_length: bool,
) -> NativeResult {
    let left_text = native_context.read_string_argument(0);
    let right_text = native_context.read_string_argument(1);
    let mut left_bytes = left_text.get_byte_slice();
    let mut right_bytes = right_text.get_byte_slice();
    if has_length {
        let compare_length = native_context.read_int_argument(2);
        if compare_length < 0 {
            return Err(native_context.create_argument_error(
                "ValueError",
                3,
                "length",
                "must be greater than or equal to 0",
            ));
        }
        let compare_length = compare_length as usize;
        left_bytes = &left_bytes[..left_bytes.len().min(compare_length)];
        right_bytes = &right_bytes[..right_bytes.len().min(compare_length)];
    }
    let ordering = if ignore_case {
        left_bytes
            .iter()
            .map(u8::to_ascii_lowercase)
            .cmp(right_bytes.iter().map(u8::to_ascii_lowercase))
    } else {
        left_bytes.cmp(right_bytes)
    };
    Ok(PhpValue::Int(ordering as i64))
}

fn run_strcmp(native_context: &mut dyn NativeContext) -> NativeResult {
    compare_strings(native_context, false, false)
}

fn run_strncmp(native_context: &mut dyn NativeContext) -> NativeResult {
    compare_strings(native_context, false, true)
}

fn run_strcasecmp(native_context: &mut dyn NativeContext) -> NativeResult {
    compare_strings(native_context, true, false)
}

fn run_strncasecmp(native_context: &mut dyn NativeContext) -> NativeResult {
    compare_strings(native_context, true, true)
}

fn run_zend_version(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::from("4.5.13"))
}

/// The order in which PHP registers its modules (the reference build's
/// `get_loaded_extensions()`); nphp lists its extensions in this order.
const MODULE_ORDER_ITEMS: &[&str] = &[
    "Core",
    "date",
    "lexbor",
    "openssl",
    "pcre",
    "sqlite3",
    "zlib",
    "ctype",
    "curl",
    "uri",
    "json",
    "fileinfo",
    "filter",
    "hash",
    "iconv",
    "SPL",
    "mbstring",
    "session",
    "standard",
    "PDO",
    "pdo_sqlite",
    "Phar",
    "posix",
    "random",
    "readline",
    "Reflection",
    "libxml",
    "SimpleXML",
    "tokenizer",
    "dom",
    "xml",
    "xmlreader",
    "xmlwriter",
    "mysqlnd",
    "mysqli",
];

/// The loaded extensions, in PHP's order.
pub fn collect_loaded_extension_names(native_context: &mut dyn NativeContext) -> Vec<String> {
    let mut extension_name_items = native_context
        .get_engine_inspector()
        .collect_extension_names();
    extension_name_items.sort_by_key(|extension_name| {
        MODULE_ORDER_ITEMS
            .iter()
            .position(|module_name| module_name.eq_ignore_ascii_case(extension_name))
            .unwrap_or(MODULE_ORDER_ITEMS.len())
    });
    extension_name_items
}

/// `extension_loaded(string $extension): bool`
fn run_extension_loaded(native_context: &mut dyn NativeContext) -> NativeResult {
    let extension_name = native_context.read_string_argument(0);
    let extension_text = extension_name.convert_to_lossy_text();
    let is_loaded = native_context
        .get_engine_inspector()
        .collect_extension_names()
        .iter()
        .any(|loaded_name| loaded_name.eq_ignore_ascii_case(&extension_text));
    Ok(PhpValue::Bool(is_loaded))
}

/// `get_loaded_extensions(bool $zend_extensions = false): array`: nphp
/// has no Zend extensions.
fn run_get_loaded_extensions(native_context: &mut dyn NativeContext) -> NativeResult {
    if native_context.read_bool_argument(0) {
        return Ok(PhpValue::Array(PhpArray::create_empty()));
    }
    let name_items = collect_loaded_extension_names(native_context)
        .iter()
        .map(|extension_name| PhpValue::from(extension_name.as_str()))
        .collect();
    Ok(PhpValue::Array(PhpArray::create_list(name_items)))
}

/// `get_extension_funcs(string $extension): array|false`: `zend` (any
/// case) means `Core`; false for an extension with no functions.
fn run_get_extension_funcs(native_context: &mut dyn NativeContext) -> NativeResult {
    let extension_name = native_context
        .read_string_argument(0)
        .convert_to_lossy_text();
    let lookup_name = if extension_name.eq_ignore_ascii_case("zend") {
        "core".to_string()
    } else {
        extension_name
    };
    let Some(extension_description) = native_context
        .get_engine_inspector()
        .describe_extension(&lookup_name)
    else {
        return Ok(PhpValue::Bool(false));
    };
    if extension_description.function_name_items.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Array(PhpArray::create_list(
        extension_description
            .function_name_items
            .into_iter()
            .map(PhpValue::String)
            .collect(),
    )))
}

fn run_gc_mem_caches(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(0))
}

/// `gc_status(): array`: the cycle collector's state and counters
/// (php-src's `zend_gc_get_status()`).
fn run_gc_status(_native_context: &mut dyn NativeContext) -> NativeResult {
    let collector_status = nphp_ext_api::nphp_runtime::cycle_collector::get_collector_status();
    let mut status_array = PhpArray::create_empty();
    let entry_items = [
        ("running", PhpValue::Bool(collector_status.is_running)),
        ("protected", PhpValue::Bool(collector_status.is_protected)),
        ("full", PhpValue::Bool(collector_status.is_full)),
        ("runs", PhpValue::Int(i64::from(collector_status.run_count))),
        (
            "collected",
            PhpValue::Int(i64::from(collector_status.collected_count)),
        ),
        (
            "threshold",
            PhpValue::Int(i64::from(collector_status.threshold_value)),
        ),
        (
            "buffer_size",
            PhpValue::Int(i64::from(collector_status.buffer_size)),
        ),
        (
            "roots",
            PhpValue::Int(i64::from(collector_status.root_count)),
        ),
        (
            "application_time",
            PhpValue::Float(collector_status.application_seconds),
        ),
        (
            "collector_time",
            PhpValue::Float(collector_status.collector_seconds),
        ),
        (
            "destructor_time",
            PhpValue::Float(collector_status.destructor_seconds),
        ),
        ("free_time", PhpValue::Float(collector_status.free_seconds)),
    ];
    for (entry_name, entry_value) in entry_items {
        status_array.set_value(ArrayKey::from(entry_name), entry_value);
    }
    Ok(PhpValue::Array(status_array))
}

/// The resource types php-src's CLI registers (`zend_fetch_list_dtor_id()`
/// knows them even when none is open).
const RESOURCE_TYPE_NAMES: &[&str] = &[
    "stream",
    "persistent stream",
    "stream filter",
    "stream-context",
    "stream factory",
    "process",
    "userfilter.bucket brigade",
    "userfilter.bucket",
];

/// `get_resource_type($resource): string`
fn run_get_resource_type(native_context: &mut dyn NativeContext) -> NativeResult {
    let resource_handle = read_resource_argument(native_context)?;
    Ok(PhpValue::from(resource_handle.get_type_name()))
}

/// `get_resource_id($resource): int`
fn run_get_resource_id(native_context: &mut dyn NativeContext) -> NativeResult {
    let resource_handle = read_resource_argument(native_context)?;
    Ok(PhpValue::Int(resource_handle.get_resource_id()))
}

/// `get_resources(?string $type = null): array`: the live resources by
/// id, of one type when asked ("Unknown" for the closed ones).
fn run_get_resources(native_context: &mut dyn NativeContext) -> NativeResult {
    let wanted_type = if native_context.get_argument_count() > 0 {
        native_context.read_optional_string_argument(0)
    } else {
        None
    };
    if let Some(wanted_type) = &wanted_type
        && wanted_type.get_byte_slice() != b"Unknown"
        && !RESOURCE_TYPE_NAMES
            .iter()
            .any(|type_name| type_name.as_bytes() == wanted_type.get_byte_slice())
    {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "type",
            "must be a valid resource type",
        ));
    }
    let mut resource_array = PhpArray::create_empty();
    for resource_handle in nphp_ext_api::nphp_runtime::php_resource::collect_live_resource_items() {
        if let Some(wanted_type) = &wanted_type
            && resource_handle.get_type_name().as_bytes() != wanted_type.get_byte_slice()
        {
            continue;
        }
        resource_array.set_value(
            nphp_ext_api::ArrayKey::Int(resource_handle.get_resource_id()),
            PhpValue::Resource(resource_handle),
        );
    }
    Ok(PhpValue::Array(resource_array))
}

/// A `resource` parameter (php-src's `Z_PARAM_RESOURCE`).
fn read_resource_argument(
    native_context: &mut dyn NativeContext,
) -> Result<nphp_ext_api::ResourceHandle, NativeError> {
    match native_context.read_argument(0).resolve_reference() {
        PhpValue::Resource(resource_handle) => Ok(resource_handle),
        other_value => Err(nphp_ext_api::php_stream::create_resource_type_error(
            native_context,
            0,
            "resource",
            &other_value,
        )),
    }
}

/// `get_included_files()` and its alias `get_required_files()`.
fn run_get_included_files(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_items = native_context
        .collect_included_files()
        .into_iter()
        .map(|included_path| nphp_ext_api::make_string_value(&included_path))
        .collect();
    Ok(PhpValue::Array(nphp_ext_api::PhpArray::create_list(
        path_items,
    )))
}
