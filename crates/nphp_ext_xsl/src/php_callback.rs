//! The PHP functions a stylesheet calls: `php:function()` and
//! `php:functionString()` in the `http://php.net/xsl` namespace, and the
//! functions of `registerPHPFunctionNS()`, ported from php-src's
//! `ext/dom/xpath_callbacks.c` and the callbacks of
//! `ext/xsl/xsltprocessor.c`.
//!
//! They run inside libxslt's transformation: the callbacks find the
//! running handler's context with `nphp_ext_libxml::with_active_context`
//! and the processor from the transformation's user data (the object's
//! id); an exception they throw is kept until the transformation returns.

use std::ffi::c_int;

use nphp_ext_api::nphp_runtime::php_object::find_live_object;
use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, ObjectHandle,
    PhpArray, PhpString, PhpValue,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlNode, xmlXPathParserContext};
use nphp_libxslt_sys as libxslt_sys;

use crate::processor_state::{read_path_argument, read_this_processor, update_processor_state};

/// The namespace of `php:function()` and `php:functionString()`.
const PHP_XSL_NAMESPACE: &[u8] = b"http://php.net/xsl";

/// php-src's `php_dom_xpath_callback_ns` mode.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CallbackMode {
    /// Nothing registered: calls fail.
    NothingRegistered,
    /// `registerPHPFunctions()` without arguments: any function by name.
    AnyFunction,
    /// Only the registered names.
    RegisteredOnly,
}

/// The callbacks of one namespace (php-src's `php_dom_xpath_callback_ns`).
#[derive(Clone)]
struct CallbackNamespace {
    callback_mode: CallbackMode,
    /// Name => callable, in registration order.
    function_items: Vec<(Vec<u8>, PhpValue)>,
}

impl CallbackNamespace {
    fn create_namespace() -> CallbackNamespace {
        CallbackNamespace {
            callback_mode: CallbackMode::NothingRegistered,
            function_items: Vec::new(),
        }
    }

    fn update_function(&mut self, function_name: Vec<u8>, callable_value: PhpValue) {
        match self
            .function_items
            .iter_mut()
            .find(|(existing_name, _)| *existing_name == function_name)
        {
            Some((_, existing_value)) => *existing_value = callable_value,
            None => self.function_items.push((function_name, callable_value)),
        }
    }
}

/// php-src's `php_dom_xpath_callbacks`: the registered functions, and the
/// values handed to or returned by them during a transformation (kept
/// alive until it ends, as php-src's `node_list`).
#[derive(Default)]
pub(crate) struct CallbackRegistry {
    php_namespace: Option<CallbackNamespace>,
    namespace_items: Vec<(Vec<u8>, CallbackNamespace)>,
    node_items: Vec<PhpValue>,
}

impl CallbackRegistry {
    pub(crate) fn take_owned_values(&mut self) -> Vec<PhpValue> {
        let mut owned_items = std::mem::take(&mut self.node_items);
        for callback_namespace in self.php_namespace.iter_mut().chain(
            self.namespace_items
                .iter_mut()
                .map(|(_, callback_namespace)| callback_namespace),
        ) {
            owned_items.extend(
                std::mem::take(&mut callback_namespace.function_items)
                    .into_iter()
                    .map(|(_, callable_value)| callable_value),
            );
        }
        owned_items
    }

    /// Every PHP value the registry holds, for the cycle collector.
    pub(crate) fn list_held_values(&self) -> Vec<&PhpValue> {
        let mut held_items: Vec<&PhpValue> = self.node_items.iter().collect();
        for callback_namespace in self.php_namespace.iter().chain(
            self.namespace_items
                .iter()
                .map(|(_, callback_namespace)| callback_namespace),
        ) {
            held_items.extend(
                callback_namespace
                    .function_items
                    .iter()
                    .map(|(_, callable_value)| callable_value),
            );
        }
        held_items
    }

    /// php-src's `php_dom_xpath_callbacks_clean_node_list()`.
    pub(crate) fn take_node_items(&mut self) -> Vec<PhpValue> {
        std::mem::take(&mut self.node_items)
    }

    /// The namespaced functions to register on a transformation (php-src's
    /// `php_dom_xpath_callbacks_delayed_lib_registration()`).
    pub(crate) fn list_namespaced_function_items(&self) -> Vec<(Vec<u8>, Vec<u8>)> {
        self.namespace_items
            .iter()
            .flat_map(|(namespace_uri, callback_namespace)| {
                callback_namespace
                    .function_items
                    .iter()
                    .map(|(function_name, _)| (namespace_uri.clone(), function_name.clone()))
            })
            .collect()
    }
}

/// Registers the functions of `registerPHPFunctionNS()` on a new
/// transformation.
///
/// # Safety
/// `transform_context` is a live transformation context.
pub(crate) unsafe fn register_namespaced_functions(
    transform_context: *mut libxslt_sys::xsltTransformContext,
    function_items: &[(Vec<u8>, Vec<u8>)],
) {
    for (namespace_uri, function_name) in function_items {
        let namespace_c = nphp_ext_libxml::make_c_string(namespace_uri);
        let name_c = nphp_ext_libxml::make_c_string(function_name);
        // SAFETY: as the caller promises; libxslt copies the strings.
        unsafe {
            libxslt_sys::xsltRegisterExtFunction(
                transform_context,
                name_c.as_ptr().cast(),
                namespace_c.as_ptr().cast(),
                Some(run_custom_function),
            );
        }
    }
}

// ---- the callbacks libxslt calls ----

/// Frees an XPath value.
struct XPathValueHandle {
    value_pointer: *mut libxml2_sys::xmlXPathObject,
}

impl Drop for XPathValueHandle {
    fn drop(&mut self) {
        if !self.value_pointer.is_null() {
            // SAFETY: the value is owned here and freed once.
            unsafe { libxml2_sys::xmlXPathFreeObject(self.value_pointer) };
        }
    }
}

/// What a node-set argument becomes (php-src's
/// `php_dom_xpath_nodeset_evaluation_mode`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum NodeSetMode {
    ToString,
    ToNodeSet,
}

/// Where the called function is looked up.
#[derive(Clone, Copy)]
enum CallbackTarget {
    /// `php:function()`: the name is the first argument.
    PhpNamespace,
    /// A function of `registerPHPFunctionNS()`.
    CustomNamespace,
}

/// php-src's `xsl_ext_function_string_php()`.
pub(crate) unsafe extern "C" fn run_php_function_string(
    parser_context: *mut xmlXPathParserContext,
    argument_count: c_int,
) {
    call_xsl_callback(
        parser_context,
        argument_count,
        NodeSetMode::ToString,
        CallbackTarget::PhpNamespace,
    );
}

/// php-src's `xsl_ext_function_object_php()`.
pub(crate) unsafe extern "C" fn run_php_function_object(
    parser_context: *mut xmlXPathParserContext,
    argument_count: c_int,
) {
    call_xsl_callback(
        parser_context,
        argument_count,
        NodeSetMode::ToNodeSet,
        CallbackTarget::PhpNamespace,
    );
}

/// php-src's `xsl_ext_function_trampoline()`.
unsafe extern "C" fn run_custom_function(
    parser_context: *mut xmlXPathParserContext,
    argument_count: c_int,
) {
    call_xsl_callback(
        parser_context,
        argument_count,
        NodeSetMode::ToNodeSet,
        CallbackTarget::CustomNamespace,
    );
}

/// php-src's `php_dom_xpath_callbacks_clean_argument_stack()`.
fn clean_argument_stack(parser_context: *mut xmlXPathParserContext, argument_count: c_int) {
    for _ in 0..argument_count.max(0) {
        // SAFETY: popping the evaluation's own stack.
        unsafe {
            let popped_value = libxml2_sys::nphp_xpath_pop_value(parser_context);
            libxml2_sys::xmlXPathFreeObject(popped_value);
        }
    }
}

/// Pushes the empty string php-src leaves when a call failed.
fn push_sentinel_value(parser_context: *mut xmlXPathParserContext) {
    // SAFETY: pushing on the evaluation's own stack.
    unsafe {
        libxml2_sys::nphp_xpath_push_value(
            parser_context,
            libxml2_sys::xmlXPathNewString(c"".as_ptr().cast()),
        );
    }
}

/// php-src's `xsl_ext_fetch_intern()`: the processor running the
/// transformation.
fn find_running_processor(parser_context: *mut xmlXPathParserContext) -> Option<ObjectHandle> {
    // SAFETY: the user data is the object id the transformation set.
    let object_id = unsafe { libxslt_sys::nphp_xslt_parser_get_private(parser_context) } as usize;
    if object_id == 0 || object_id > u32::MAX as usize {
        return None;
    }
    let object_handle = find_live_object(object_id as u32)?;
    crate::processor_state::find_processor_payload(&object_handle)?;
    Some(object_handle)
}

fn call_xsl_callback(
    parser_context: *mut xmlXPathParserContext,
    argument_count: c_int,
    node_set_mode: NodeSetMode,
    callback_target: CallbackTarget,
) {
    if parser_context.is_null() {
        return;
    }
    let call_outcome = nphp_ext_libxml::with_active_context(|native_context| {
        let Some(processor_object) = find_running_processor(parser_context) else {
            clean_argument_stack(parser_context, argument_count);
            return;
        };
        let call_result = match callback_target {
            CallbackTarget::PhpNamespace => call_php_namespace(
                native_context,
                &processor_object,
                parser_context,
                argument_count,
                node_set_mode,
            ),
            CallbackTarget::CustomNamespace => call_custom_namespace(
                native_context,
                &processor_object,
                parser_context,
                argument_count,
                node_set_mode,
            ),
        };
        if let Err(native_error) = call_result {
            // php-src throws its own errors over a pending exception (which
            // becomes their previous one), so the latest is the one seen.
            if matches!(&native_error, NativeError::Throw { error_message, .. } if !error_message.is_empty())
            {
                nphp_ext_libxml::take_callback_error(native_context);
            }
            nphp_ext_libxml::keep_callback_error(native_context, native_error);
            push_sentinel_value(parser_context);
        }
    });
    if call_outcome.is_none() {
        clean_argument_stack(parser_context, argument_count);
    }
}

/// php-src's `xsl_proxy_factory()`: the object of a node handed to PHP
/// code. A node of another document than the transformation's (one of
/// `document()`, a result tree fragment) is copied into it first, since
/// libxslt frees those documents with the transformation.
fn create_node_argument(
    native_context: &mut dyn NativeContext,
    parser_context: *mut xmlXPathParserContext,
    item_node: *mut xmlNode,
) -> NativeResult {
    if item_node.is_null() {
        return Ok(PhpValue::Null);
    }
    // SAFETY: a live node of the evaluation's node-set.
    let node_type = unsafe { (*item_node).type_ };
    if node_type == libxml2_sys::XML_NAMESPACE_DECL {
        // An XPath namespace node is an `xmlNs`, which the DOM wrapper
        // can't take as a node.
        return Ok(PhpValue::Null);
    }
    let mut node_pointer = item_node;
    // SAFETY: the transformation's main document and a live node.
    unsafe {
        let main_document = libxslt_sys::nphp_xslt_parser_get_main_document(parser_context);
        if !main_document.is_null() && (*node_pointer).doc != main_document {
            node_pointer = libxml2_sys::xmlDocCopyNode(node_pointer, main_document, 1);
            if node_pointer.is_null() {
                return Ok(PhpValue::Null);
            }
        }
    }
    match nphp_ext_libxml::wrap_libxml_node(native_context, node_pointer) {
        Some(wrap_result) => wrap_result,
        None => {
            if node_pointer != item_node {
                // SAFETY: the copy made above, which nothing holds.
                unsafe { libxml2_sys::xmlFreeNode(node_pointer) };
            }
            Err(NativeError::create_throw(
                "Error",
                "Nodes can't be passed to PHP functions without the dom extension",
            ))
        }
    }
}

/// php-src's `php_dom_xpath_callback_fetch_args()`.
fn fetch_callback_arguments(
    native_context: &mut dyn NativeContext,
    parser_context: *mut xmlXPathParserContext,
    parameter_count: usize,
    node_set_mode: NodeSetMode,
) -> Result<Vec<PhpValue>, NativeError> {
    let mut argument_items = vec![PhpValue::Null; parameter_count];
    let mut fetch_error = None;
    for parameter_index in (0..parameter_count).rev() {
        // SAFETY: popping the evaluation's own stack.
        let popped_value = unsafe { libxml2_sys::nphp_xpath_pop_value(parser_context) };
        if popped_value.is_null() {
            continue;
        }
        let popped_handle = XPathValueHandle {
            value_pointer: popped_value,
        };
        if fetch_error.is_some() {
            continue;
        }
        // SAFETY: a live XPath value.
        let argument_value = unsafe {
            match libxml2_sys::nphp_xpath_object_type(popped_value) {
                libxml2_sys::XPATH_STRING => Ok(PhpValue::String(PhpString::from(
                    libxml2_sys::read_xml_bytes(libxml2_sys::nphp_xpath_object_string(
                        popped_value,
                    )),
                ))),
                libxml2_sys::XPATH_BOOLEAN => Ok(PhpValue::Bool(
                    libxml2_sys::nphp_xpath_object_bool(popped_value) != 0,
                )),
                libxml2_sys::XPATH_NUMBER => Ok(PhpValue::Float(
                    libxml2_sys::nphp_xpath_object_float(popped_value),
                )),
                libxml2_sys::XPATH_NODESET if node_set_mode == NodeSetMode::ToNodeSet => {
                    let node_set = libxml2_sys::nphp_xpath_object_nodeset(popped_value);
                    let node_count = libxml2_sys::nphp_nodeset_count(node_set);
                    let mut node_array = PhpArray::create_empty();
                    let mut node_error = None;
                    for node_index in 0..node_count {
                        let item_node = libxml2_sys::nphp_nodeset_item(node_set, node_index);
                        match create_node_argument(native_context, parser_context, item_node) {
                            Ok(item_value) => {
                                let _ = node_array.push_value(item_value);
                            }
                            Err(native_error) => {
                                node_error = Some(native_error);
                                break;
                            }
                        }
                    }
                    match node_error {
                        Some(native_error) => Err(native_error),
                        None => Ok(PhpValue::Array(node_array)),
                    }
                }
                _ => Ok(PhpValue::String(PhpString::from(
                    libxml2_sys::take_xml_string(libxml2_sys::xmlXPathCastToString(popped_value))
                        .unwrap_or_default(),
                ))),
            }
        };
        drop(popped_handle);
        match argument_value {
            Ok(argument_value) => argument_items[parameter_index] = argument_value,
            Err(native_error) => fetch_error = Some(native_error),
        }
    }
    match fetch_error {
        Some(native_error) => Err(native_error),
        None => Ok(argument_items),
    }
}

/// php-src's `php_dom_xpath_callback_cleanup_args()`: arguments holding
/// objects stay alive until the transformation ends.
fn keep_callback_arguments(processor_object: &ObjectHandle, argument_items: Vec<PhpValue>) {
    let kept_items: Vec<PhpValue> = argument_items
        .into_iter()
        .filter(|argument_value| matches!(argument_value, PhpValue::Object(_) | PhpValue::Array(_)))
        .collect();
    if !kept_items.is_empty() {
        update_processor_state(processor_object, |processor_state| {
            processor_state
                .callback_registry
                .node_items
                .extend(kept_items)
        });
    }
}

/// php-src's `php_dom_xpath_callbacks_call_php_ns()`.
fn call_php_namespace(
    native_context: &mut dyn NativeContext,
    processor_object: &ObjectHandle,
    parser_context: *mut xmlXPathParserContext,
    argument_count: c_int,
    node_set_mode: NodeSetMode,
) -> Result<(), NativeError> {
    if argument_count <= 0 {
        return Err(NativeError::create_throw(
            "Error",
            "Function name must be passed as the first argument",
        ));
    }
    let parameter_count = (argument_count - 1) as usize;
    let argument_items = match fetch_callback_arguments(
        native_context,
        parser_context,
        parameter_count,
        node_set_mode,
    ) {
        Ok(argument_items) => argument_items,
        Err(native_error) => {
            clean_argument_stack(parser_context, 1);
            return Err(native_error);
        }
    };
    // SAFETY: the last value on the stack is the function's name.
    let name_value = unsafe { libxml2_sys::nphp_xpath_pop_value(parser_context) };
    let name_handle = XPathValueHandle {
        value_pointer: name_value,
    };
    // SAFETY: a live XPath value.
    let name_pointer = if name_value.is_null() {
        std::ptr::null()
    } else {
        unsafe { libxml2_sys::nphp_xpath_object_string(name_value) }
    };
    let call_result = if name_pointer.is_null() {
        Err(NativeError::create_type_error(
            "Handler name must be a string",
        ))
    } else {
        // SAFETY: a NUL-terminated string of the live value.
        let function_name = unsafe { libxml2_sys::read_xml_bytes(name_pointer) }.to_vec();
        let php_namespace = update_processor_state(processor_object, |processor_state| {
            processor_state.callback_registry.php_namespace.clone()
        })
        .flatten();
        dispatch_callback(
            native_context,
            processor_object,
            php_namespace.as_ref(),
            parser_context,
            argument_items.clone(),
            &function_name,
        )
    };
    drop(name_handle);
    keep_callback_arguments(processor_object, argument_items);
    call_result
}

/// php-src's `php_dom_xpath_callbacks_call_custom_ns()`.
fn call_custom_namespace(
    native_context: &mut dyn NativeContext,
    processor_object: &ObjectHandle,
    parser_context: *mut xmlXPathParserContext,
    argument_count: c_int,
    node_set_mode: NodeSetMode,
) -> Result<(), NativeError> {
    let argument_items = fetch_callback_arguments(
        native_context,
        parser_context,
        argument_count.max(0) as usize,
        node_set_mode,
    )?;
    // SAFETY: the function being called, set by libxml2.
    let (namespace_bytes, function_name) = unsafe {
        (
            libxml2_sys::read_xml_bytes(libxml2_sys::nphp_xpath_parser_get_function_uri(
                parser_context,
            ))
            .to_vec(),
            libxml2_sys::read_xml_bytes(libxml2_sys::nphp_xpath_parser_get_function_name(
                parser_context,
            ))
            .to_vec(),
        )
    };
    let callback_namespace = update_processor_state(processor_object, |processor_state| {
        processor_state
            .callback_registry
            .namespace_items
            .iter()
            .find(|(registered_namespace, _)| *registered_namespace == namespace_bytes)
            .map(|(_, callback_namespace)| callback_namespace.clone())
    })
    .flatten();
    let call_result = dispatch_callback(
        native_context,
        processor_object,
        callback_namespace.as_ref(),
        parser_context,
        argument_items.clone(),
        &function_name,
    );
    keep_callback_arguments(processor_object, argument_items);
    call_result
}

/// php-src's `php_dom_xpath_callback_dispatch()`.
fn dispatch_callback(
    native_context: &mut dyn NativeContext,
    processor_object: &ObjectHandle,
    callback_namespace: Option<&CallbackNamespace>,
    parser_context: *mut xmlXPathParserContext,
    argument_items: Vec<PhpValue>,
    function_name: &[u8],
) -> Result<(), NativeError> {
    let Some(callback_namespace) = callback_namespace.filter(|callback_namespace| {
        callback_namespace.callback_mode != CallbackMode::NothingRegistered
    }) else {
        return Err(NativeError::create_throw(
            "Error",
            "No callbacks were registered",
        ));
    };
    let callable_value = if callback_namespace.callback_mode == CallbackMode::AnyFunction {
        let callable_value = PhpValue::String(PhpString::from(function_name));
        // php-src's zend_call_function() on a function name that isn't
        // callable. A `Class::method` name is left to the call, whose
        // autoloading may throw.
        if !function_name.windows(2).any(|byte_pair| byte_pair == b"::")
            && !native_context.check_callable(&callable_value)
        {
            return Err(NativeError::create_throw(
                "Error",
                format!(
                    "Invalid callback {}, {}",
                    String::from_utf8_lossy(function_name),
                    describe_callable_error(&callable_value)
                ),
            ));
        }
        callable_value
    } else {
        match callback_namespace
            .function_items
            .iter()
            .find(|(registered_name, _)| registered_name.as_slice() == function_name)
        {
            Some((_, callable_value)) => callable_value.clone(),
            None => {
                return Err(NativeError::create_throw(
                    "Error",
                    format!(
                        "No callback handler \"{}\" registered",
                        String::from_utf8_lossy(function_name)
                    ),
                ));
            }
        }
    };
    if nphp_ext_libxml::has_pending_exception(native_context) {
        // php-src calls nothing while an exception is pending.
        return Err(NativeError::create_throw("Error", ""));
    }
    let returned_value = native_context.call_value(&callable_value, argument_items)?;
    let returned_value = returned_value.resolve_reference();
    let pushed_value = match &returned_value {
        PhpValue::Object(object_handle)
            if native_context.is_instance_of(object_handle, "DOMNode") =>
        {
            let node_pointer =
                nphp_ext_libxml::import_object_node(object_handle)?.unwrap_or(std::ptr::null_mut());
            update_processor_state(processor_object, |processor_state| {
                processor_state
                    .callback_registry
                    .node_items
                    .push(returned_value.clone())
            });
            // SAFETY: a live node, kept alive until the transformation
            // ends.
            unsafe { libxml2_sys::xmlXPathNewNodeSet(node_pointer) }
        }
        PhpValue::Bool(bool_value) => {
            // SAFETY: plain libxml2 call.
            unsafe { libxml2_sys::xmlXPathNewBoolean(*bool_value as c_int) }
        }
        PhpValue::Object(_) => {
            return Err(NativeError::create_type_error(
                "Only objects that are instances of DOM nodes can be converted to an XPath expression",
            ));
        }
        other_value => {
            let value_text = native_context.convert_to_string(other_value)?;
            let value_c = nphp_ext_libxml::make_c_string(value_text.get_byte_slice());
            // SAFETY: plain libxml2 call.
            unsafe { libxml2_sys::xmlXPathNewString(value_c.as_ptr().cast()) }
        }
    };
    // SAFETY: pushing on the evaluation's own stack.
    unsafe { libxml2_sys::nphp_xpath_push_value(parser_context, pushed_value) };
    Ok(())
}

// ---- registration ----

/// php-src's `php_dom_xpath_is_callback_name_valid()`.
fn is_callback_name_valid(name_bytes: &[u8], should_check_ncname: bool) -> bool {
    if name_bytes.is_empty() || name_bytes.contains(&0) {
        return false;
    }
    if should_check_ncname {
        let name_c = nphp_ext_libxml::make_c_string(name_bytes);
        // SAFETY: plain libxml2 call.
        return unsafe { libxml2_sys::xmlValidateNCName(name_c.as_ptr().cast(), 0) } == 0;
    }
    true
}

/// The text php-src's `zend_is_callable_ex()` gives for a value that
/// isn't callable.
fn describe_callable_error(callable_value: &PhpValue) -> String {
    match callable_value {
        PhpValue::String(function_name) => format!(
            "function \"{}\" not found or invalid function name",
            function_name.convert_to_lossy_text()
        ),
        PhpValue::Array(_) => "array callback must have exactly two members".to_string(),
        _ => "no array or string given".to_string(),
    }
}

/// `XSLTProcessor::registerPHPFunctions()` (php-src's
/// `php_dom_xpath_callbacks_update_method_handler()` with
/// `PHP_DOM_XPATH_CALLBACK_NAME_VALIDATE_NULLS`).
pub(crate) fn run_register_php_functions(native_context: &mut dyn NativeContext) -> NativeResult {
    let restrict_value = native_context.read_argument(0).resolve_reference();
    let processor_object = read_this_processor(native_context)?;
    let mut php_namespace = update_processor_state(&processor_object, |processor_state| {
        processor_state.callback_registry.php_namespace.clone()
    })
    .flatten()
    .unwrap_or_else(CallbackNamespace::create_namespace);
    let update_result = match &restrict_value {
        PhpValue::Array(callable_array) => {
            let mut update_result = Ok(());
            for (entry_key, entry_value) in callable_array.iterate_entry_items() {
                let entry_value = entry_value.resolve_reference();
                if !native_context.check_callable(&entry_value) {
                    update_result = Err(native_context.create_argument_error(
                        "TypeError",
                        1,
                        "functions",
                        &format!(
                            "must be an array with valid callbacks as values, {}",
                            describe_callable_error(&entry_value)
                        ),
                    ));
                    break;
                }
                let function_name = match entry_key {
                    ArrayKey::String(key_text) => key_text.get_byte_slice().to_vec(),
                    ArrayKey::Int(_) => match native_context.convert_to_string(&entry_value) {
                        Ok(name_text) => name_text.get_byte_slice().to_vec(),
                        Err(native_error) => {
                            update_result = Err(native_error);
                            break;
                        }
                    },
                };
                if !is_callback_name_valid(&function_name, false) {
                    update_result = Err(native_context.create_argument_error(
                        "ValueError",
                        1,
                        "functions",
                        "must be an array containing valid callback names",
                    ));
                    break;
                }
                php_namespace.update_function(function_name, entry_value.clone());
            }
            if update_result.is_ok() {
                php_namespace.callback_mode = CallbackMode::RegisteredOnly;
            }
            update_result
        }
        PhpValue::String(function_name) => {
            if !is_callback_name_valid(function_name.get_byte_slice(), false) {
                Err(native_context.create_argument_error(
                    "ValueError",
                    1,
                    "functions",
                    "must be a valid callback name",
                ))
            } else if !native_context.check_callable(&restrict_value) {
                Err(native_context.create_argument_error(
                    "TypeError",
                    1,
                    "functions",
                    &format!(
                        "must be a callable, {}",
                        describe_callable_error(&restrict_value)
                    ),
                ))
            } else {
                php_namespace.update_function(
                    function_name.get_byte_slice().to_vec(),
                    restrict_value.clone(),
                );
                php_namespace.callback_mode = CallbackMode::RegisteredOnly;
                Ok(())
            }
        }
        _ => {
            php_namespace.callback_mode = CallbackMode::AnyFunction;
            Ok(())
        }
    };
    // php-src keeps what was registered before a failure.
    update_processor_state(&processor_object, |processor_state| {
        processor_state.callback_registry.php_namespace = Some(php_namespace);
    });
    update_result.map(|()| PhpValue::Null)
}

/// `XSLTProcessor::registerPHPFunctionNS()`.
pub(crate) fn run_register_php_function_ns(native_context: &mut dyn NativeContext) -> NativeResult {
    let namespace_uri = read_path_argument(native_context, 0, "namespaceURI")?;
    let function_name = read_path_argument(native_context, 1, "name")?;
    let callable_value = native_context.read_argument(2).resolve_reference();
    if namespace_uri.get_byte_slice() == PHP_XSL_NAMESPACE {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "namespaceURI",
            "must not be \"http://php.net/xsl\" because it is reserved by PHP",
        ));
    }
    if !is_callback_name_valid(function_name.get_byte_slice(), true) {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "name",
            "must be a valid callback name",
        ));
    }
    let processor_object = read_this_processor(native_context)?;
    let namespace_bytes = namespace_uri.get_byte_slice().to_vec();
    update_processor_state(&processor_object, |processor_state| {
        let namespace_items = &mut processor_state.callback_registry.namespace_items;
        let namespace_index = match namespace_items
            .iter()
            .position(|(registered_namespace, _)| *registered_namespace == namespace_bytes)
        {
            Some(namespace_index) => namespace_index,
            None => {
                namespace_items.push((
                    namespace_bytes.clone(),
                    CallbackNamespace::create_namespace(),
                ));
                namespace_items.len() - 1
            }
        };
        let callback_namespace = &mut namespace_items[namespace_index].1;
        callback_namespace.update_function(function_name.get_byte_slice().to_vec(), callable_value);
        callback_namespace.callback_mode = CallbackMode::RegisteredOnly;
    });
    Ok(PhpValue::Null)
}
