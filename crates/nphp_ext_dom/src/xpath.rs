//! `DOMXPath`, ported from php-src's `xpath.c` and `xpath_callbacks.c`
//! (the legacy DOM's paths).
//!
//! The XPath context belongs to the object (`XPathState`) and keeps its
//! document alive. PHP functions called from an expression
//! (`php:function()`, `php:functionString()` and the functions of
//! `registerPhpFunctionNS()`) run inside libxml2's evaluation: the
//! callbacks find the running handler's context with
//! `nphp_ext_libxml::with_active_context`, and an exception they throw is
//! kept until the evaluation returns.

use std::cell::Cell;
use std::ffi::{c_int, c_void};
use std::rc::Rc;

use nphp_ext_api::nphp_runtime::php_object::find_live_object;
use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString, PhpValue,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlNode, xmlNs, xmlXPathContext, xmlXPathParserContext};

use crate::dom_object::{
    DocumentHolder, DomObject, INVALID_STATE_ERR, create_node_value, finish_libxml_call,
    make_c_text, raise_dom_error, read_node_argument, read_text, read_this_object, run_libxml,
    take_text,
};
use crate::node_list::{ListKind, create_list_object};

/// The namespace of `php:function()` and `php:functionString()`.
const PHP_XPATH_NAMESPACE: &[u8] = b"http://php.net/xpath";

/// php-src's `php_dom_xpath_callback_ns` mode.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CallbackMode {
    /// Nothing registered: calls fail.
    NothingRegistered,
    /// `registerPhpFunctions()` without arguments: any function by name.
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

/// The libxml2 XPath context of a `DOMXPath`, freed with it.
struct ContextHandle {
    context_pointer: *mut xmlXPathContext,
}

impl Drop for ContextHandle {
    fn drop(&mut self) {
        if !self.context_pointer.is_null() {
            // SAFETY: the context is owned here and freed once.
            unsafe { libxml2_sys::xmlXPathFreeContext(self.context_pointer) };
        }
    }
}

/// php-src's `dom_xpath_object`: the XPath context, the PHP functions
/// registered on it and the nodes passed to them (kept alive while the
/// object lives, as php-src's `node_list`).
pub(crate) struct XPathState {
    pub register_node_namespaces: bool,
    // Dropped before the holder: the context goes first.
    context_handle: Option<ContextHandle>,
    document_holder: Option<Rc<DocumentHolder>>,
    php_namespace: Option<CallbackNamespace>,
    namespace_items: Vec<(Vec<u8>, CallbackNamespace)>,
    node_items: Vec<PhpValue>,
    evaluation_depth: Cell<u32>,
}

impl Default for XPathState {
    fn default() -> Self {
        XPathState {
            register_node_namespaces: true,
            context_handle: None,
            document_holder: None,
            php_namespace: None,
            namespace_items: Vec::new(),
            node_items: Vec::new(),
            evaluation_depth: Cell::new(0),
        }
    }
}

impl Drop for XPathState {
    fn drop(&mut self) {
        // The context goes before the document it points at.
        drop(self.context_handle.take());
        drop(self.document_holder.take());
    }
}

impl XPathState {
    pub(crate) fn take_owned_values(&mut self) -> Vec<PhpValue> {
        let mut owned_items = std::mem::take(&mut self.node_items);
        for callback_namespace in self.php_namespace.iter_mut().chain(
            self.namespace_items
                .iter_mut()
                .map(|(_, namespace)| namespace),
        ) {
            owned_items.extend(
                std::mem::take(&mut callback_namespace.function_items)
                    .into_iter()
                    .map(|(_, callable_value)| callable_value),
            );
        }
        owned_items
    }

    fn get_context(&self) -> *mut xmlXPathContext {
        self.context_handle
            .as_ref()
            .map_or(std::ptr::null_mut(), |context_handle| {
                context_handle.context_pointer
            })
    }
}

/// The XPath context of a `DOMXPath` object (null before construction).
fn read_context_pointer(xpath_object: &DomObject) -> *mut xmlXPathContext {
    xpath_object
        .read_payload()
        .xpath_state
        .borrow()
        .as_ref()
        .map_or(std::ptr::null_mut(), XPathState::get_context)
}

/// Runs `state_update` on the object's state, made when missing.
fn update_xpath_state<ResultType>(
    xpath_object: &DomObject,
    state_update: impl FnOnce(&mut XPathState) -> ResultType,
) -> ResultType {
    let mut state_guard = xpath_object.read_payload().xpath_state.borrow_mut();
    state_update(state_guard.get_or_insert_with(XPathState::default))
}

/// The `document` property.
pub(crate) fn read_xpath_document(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let context_pointer = read_context_pointer(dom_object);
    let document_pointer = if context_pointer.is_null() {
        std::ptr::null_mut()
    } else {
        // SAFETY: a live XPath context.
        unsafe { libxml2_sys::nphp_xpath_get_document(context_pointer) }
    };
    if document_pointer.is_null() {
        raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
        return Ok(PhpValue::Null);
    }
    create_node_value(native_context, document_pointer.cast(), Some(dom_object))
}

/// The `registerNodeNamespaces` property.
pub(crate) fn read_register_node_namespaces(
    _native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    Ok(PhpValue::Bool(
        dom_object
            .read_payload()
            .xpath_state
            .borrow()
            .as_ref()
            .is_none_or(|xpath_state| xpath_state.register_node_namespaces),
    ))
}

pub(crate) fn write_register_node_namespaces(
    _native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    update_xpath_state(dom_object, |xpath_state| {
        xpath_state.register_node_namespaces = matches!(new_value, PhpValue::Bool(true));
    });
    Ok(())
}

/// php-src's `dom_xpath_construct()`.
pub(crate) fn run_xpath_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let register_node_namespaces = if native_context.is_argument_passed(1) {
        native_context.read_bool_argument(1)
    } else {
        true
    };
    let xpath_object = read_this_object(native_context)?;
    let is_evaluating = xpath_object
        .read_payload()
        .xpath_state
        .borrow()
        .as_ref()
        .is_some_and(|xpath_state| xpath_state.evaluation_depth.get() > 0);
    if is_evaluating {
        return Err(NativeError::create_throw(
            "Error",
            format!(
                "Cannot call {}::__construct() while an XPath evaluation is in progress",
                xpath_object.object_handle.get_display_class_name()
            ),
        ));
    }
    let (document_object, document_node) = read_node_argument(native_context, 0)?;
    // SAFETY: a live document.
    let context_pointer = unsafe { libxml2_sys::xmlXPathNewContext(document_node.cast()) };
    if context_pointer.is_null() {
        raise_dom_error(native_context, INVALID_STATE_ERR, true)?;
        return Ok(PhpValue::Null);
    }
    // SAFETY: a new context; the callbacks live as long as the program,
    // and the user data is the object's id, checked when used.
    unsafe {
        libxml2_sys::xmlXPathRegisterFuncNS(
            context_pointer,
            c"functionString".as_ptr().cast(),
            c"http://php.net/xpath".as_ptr().cast(),
            Some(run_php_function_string),
        );
        libxml2_sys::xmlXPathRegisterFuncNS(
            context_pointer,
            c"function".as_ptr().cast(),
            c"http://php.net/xpath".as_ptr().cast(),
            Some(run_php_function_object),
        );
        libxml2_sys::nphp_xpath_set_user_data(
            context_pointer,
            xpath_object.object_handle.get_object_id() as usize as *mut c_void,
        );
    }
    let document_holder = document_object.read_holder();
    let old_state = xpath_object
        .read_payload()
        .xpath_state
        .replace(Some(XPathState {
            register_node_namespaces,
            context_handle: Some(ContextHandle { context_pointer }),
            document_holder: document_holder.clone(),
            php_namespace: None,
            namespace_items: Vec::new(),
            node_items: Vec::new(),
            evaluation_depth: Cell::new(0),
        }));
    drop(old_state);
    *xpath_object.read_payload().document_holder.borrow_mut() = document_holder;
    Ok(PhpValue::Null)
}

pub(crate) fn run_xpath_register_namespace(native_context: &mut dyn NativeContext) -> NativeResult {
    let namespace_prefix = native_context.read_string_argument(0);
    let namespace_uri = native_context.read_string_argument(1);
    let xpath_object = read_this_object(native_context)?;
    let context_pointer = read_context_pointer(&xpath_object);
    if context_pointer.is_null() {
        return Err(NativeError::create_throw("Error", "Invalid XPath Context"));
    }
    let prefix_c = make_c_text(namespace_prefix.get_byte_slice());
    let uri_c = make_c_text(namespace_uri.get_byte_slice());
    // SAFETY: a live context.
    let register_status = unsafe {
        libxml2_sys::xmlXPathRegisterNs(
            context_pointer,
            prefix_c.as_ptr().cast(),
            uri_c.as_ptr().cast(),
        )
    };
    Ok(PhpValue::Bool(register_status == 0))
}

pub(crate) fn run_xpath_query(native_context: &mut dyn NativeContext) -> NativeResult {
    evaluate_expression(native_context, true)
}

pub(crate) fn run_xpath_evaluate(native_context: &mut dyn NativeContext) -> NativeResult {
    evaluate_expression(native_context, false)
}

/// Frees an XPath result.
struct ResultHandle {
    result_pointer: *mut libxml2_sys::xmlXPathObject,
}

impl Drop for ResultHandle {
    fn drop(&mut self) {
        if !self.result_pointer.is_null() {
            // SAFETY: the result is owned here and freed once.
            unsafe { libxml2_sys::xmlXPathFreeObject(self.result_pointer) };
        }
    }
}

/// php-src's `php_xpath_eval()`.
fn evaluate_expression(native_context: &mut dyn NativeContext, is_query: bool) -> NativeResult {
    let expression_text = native_context.read_string_argument(0);
    let xpath_object = read_this_object(native_context)?;
    let mut register_node_namespaces = xpath_object
        .read_payload()
        .xpath_state
        .borrow()
        .as_ref()
        .is_none_or(|xpath_state| xpath_state.register_node_namespaces);
    let context_node = match native_context.read_argument(1).resolve_reference() {
        PhpValue::Object(_) => Some(read_node_argument(native_context, 1)?),
        _ => None,
    };
    if native_context.is_argument_passed(2) {
        register_node_namespaces = native_context.read_bool_argument(2);
    }
    let context_pointer = read_context_pointer(&xpath_object);
    if context_pointer.is_null() {
        return Err(NativeError::create_throw("Error", "Invalid XPath Context"));
    }
    // SAFETY: a live context.
    let document_pointer = unsafe { libxml2_sys::nphp_xpath_get_document(context_pointer) };
    if document_pointer.is_null() {
        native_context.report_warning("Invalid XPath Document Pointer");
        return Ok(PhpValue::Bool(false));
    }
    let mut node_pointer =
        context_node.map_or(std::ptr::null_mut(), |(_, node_pointer)| node_pointer);
    if node_pointer.is_null() {
        // SAFETY: a live document.
        node_pointer = unsafe { libxml2_sys::xmlDocGetRootElement(document_pointer) };
    }
    // SAFETY: a live node.
    if !node_pointer.is_null() && unsafe { (*node_pointer).doc } != document_pointer {
        return Err(NativeError::create_throw(
            "Error",
            "Node from wrong document",
        ));
    }
    let expression_c = make_c_text(expression_text.get_byte_slice());
    update_xpath_state(&xpath_object, |xpath_state| {
        xpath_state
            .evaluation_depth
            .set(xpath_state.evaluation_depth.get() + 1);
    });
    let result_pointer = run_libxml(native_context, || {
        // SAFETY: a live context; its node and namespaces are restored.
        unsafe {
            let old_node = libxml2_sys::nphp_xpath_get_node(context_pointer);
            let mut old_count: c_int = 0;
            let old_namespaces =
                libxml2_sys::nphp_xpath_get_namespaces(context_pointer, &mut old_count);
            libxml2_sys::nphp_xpath_set_node(context_pointer, node_pointer);
            let mut namespace_list: *mut *mut xmlNs = std::ptr::null_mut();
            if register_node_namespaces && !node_pointer.is_null() {
                namespace_list = libxml2_sys::xmlGetNsList((*node_pointer).doc, node_pointer);
                let mut namespace_count = 0;
                if !namespace_list.is_null() {
                    while !(*namespace_list.add(namespace_count)).is_null() {
                        namespace_count += 1;
                    }
                }
                libxml2_sys::nphp_xpath_set_namespaces(
                    context_pointer,
                    namespace_list,
                    namespace_count as c_int,
                );
            }
            let result_pointer =
                libxml2_sys::xmlXPathEvalExpression(expression_c.as_ptr().cast(), context_pointer);
            libxml2_sys::nphp_xpath_set_node(context_pointer, old_node);
            libxml2_sys::nphp_xpath_set_namespaces(context_pointer, old_namespaces, old_count);
            if !namespace_list.is_null() {
                libxml2_sys::nphp_xml_free(namespace_list.cast());
            }
            result_pointer
        }
    });
    update_xpath_state(&xpath_object, |xpath_state| {
        xpath_state
            .evaluation_depth
            .set(xpath_state.evaluation_depth.get().saturating_sub(1));
    });
    let result_handle = ResultHandle { result_pointer };
    if result_pointer.is_null() {
        return finish_libxml_call(native_context, Ok(PhpValue::Bool(false)));
    }
    // SAFETY: a live result.
    let result_type = unsafe { libxml2_sys::nphp_xpath_object_type(result_pointer) };
    let call_result = if is_query || result_type == libxml2_sys::XPATH_NODESET {
        let mut node_items = Vec::new();
        if result_type == libxml2_sys::XPATH_NODESET {
            // SAFETY: a live node-set result.
            let node_set = unsafe { libxml2_sys::nphp_xpath_object_nodeset(result_pointer) };
            // SAFETY: as above.
            let node_count = unsafe { libxml2_sys::nphp_nodeset_count(node_set) };
            for node_index in 0..node_count {
                // SAFETY: an index within the set.
                let item_node = unsafe { libxml2_sys::nphp_nodeset_item(node_set, node_index) };
                node_items.push(create_result_value(
                    native_context,
                    &xpath_object,
                    item_node,
                )?);
            }
        }
        create_list_object(native_context, &xpath_object, ListKind::NodeSet(node_items))
    } else {
        // SAFETY: a live result of a scalar type.
        unsafe {
            match result_type {
                libxml2_sys::XPATH_BOOLEAN => Ok(PhpValue::Bool(
                    libxml2_sys::nphp_xpath_object_bool(result_pointer) != 0,
                )),
                libxml2_sys::XPATH_NUMBER => Ok(PhpValue::Float(
                    libxml2_sys::nphp_xpath_object_float(result_pointer),
                )),
                libxml2_sys::XPATH_STRING => Ok(PhpValue::String(PhpString::from(read_text(
                    libxml2_sys::nphp_xpath_object_string(result_pointer),
                )))),
                _ => Ok(PhpValue::Null),
            }
        }
    };
    drop(result_handle);
    finish_libxml_call(native_context, call_result)
}

/// php-src's `dom_xpath_intern_for_doc()`: the object whose document new
/// node objects share: the XPath's, or that of a node passed to a PHP
/// function.
fn find_creator_object(xpath_object: &DomObject, node_pointer: *mut xmlNode) -> DomObject {
    // SAFETY: a live node.
    let node_document = unsafe { (*node_pointer).doc };
    let holds_document = |dom_object: &DomObject| {
        dom_object
            .read_holder()
            .is_some_and(|document_holder| document_holder.document_pointer.get() == node_document)
    };
    if holds_document(xpath_object) {
        return xpath_object.clone();
    }
    let node_items = xpath_object
        .read_payload()
        .xpath_state
        .borrow()
        .as_ref()
        .map(|xpath_state| xpath_state.node_items.clone())
        .unwrap_or_default();
    let mut pending_items = node_items;
    while let Some(pending_value) = pending_items.pop() {
        match pending_value {
            PhpValue::Object(object_handle) => {
                if let Some(dom_object) = DomObject::find_dom_object(&object_handle)
                    && holds_document(&dom_object)
                {
                    return dom_object;
                }
            }
            PhpValue::Array(value_array) => pending_items.extend(
                value_array
                    .iterate_entry_items()
                    .map(|(_, entry_value)| entry_value.clone()),
            ),
            _ => {}
        }
    }
    xpath_object.clone()
}

/// A node of a result: its object, or a `DOMNameSpaceNode` for a
/// namespace node.
fn create_result_value(
    native_context: &mut dyn NativeContext,
    xpath_object: &DomObject,
    item_node: *mut xmlNode,
) -> NativeResult {
    if item_node.is_null() {
        return Ok(PhpValue::Null);
    }
    // SAFETY: a live node (or an XPath namespace node, whose `next`
    // field, read as `_private`, is its element).
    unsafe {
        if (*item_node).type_ == libxml2_sys::XML_NAMESPACE_DECL {
            let parent_node = (*item_node)._private.cast::<xmlNode>();
            let creator_object = find_creator_object(xpath_object, parent_node);
            return create_fake_namespace_node(
                native_context,
                parent_node,
                item_node.cast(),
                &creator_object,
            );
        }
    }
    let creator_object = find_creator_object(xpath_object, item_node);
    create_node_value(native_context, item_node, Some(&creator_object))
}

/// php-src's `php_dom_create_fake_namespace_decl()`: a
/// `DOMNameSpaceNode` for a namespace declaration of `parent_node`,
/// which keeps the element's object alive.
pub(crate) fn create_fake_namespace_node(
    native_context: &mut dyn NativeContext,
    parent_node: *mut xmlNode,
    original_namespace: *mut xmlNs,
    creator_object: &DomObject,
) -> NativeResult {
    let parent_value = create_node_value(native_context, parent_node, Some(creator_object))?;
    let PhpValue::Object(parent_handle) = &parent_value else {
        return Ok(PhpValue::Null);
    };
    let parent_object = DomObject::find_dom_object(parent_handle);
    // SAFETY: plain libxml2 calls making DOM's own fake node.
    let fake_node = unsafe {
        let document_pointer = if parent_node.is_null() {
            std::ptr::null_mut()
        } else {
            (*parent_node).doc
        };
        let fake_namespace = libxml2_sys::xmlNewNs(
            std::ptr::null_mut(),
            (*original_namespace).href,
            std::ptr::null(),
        );
        let fake_node = if !(*original_namespace).prefix.is_null() {
            (*fake_namespace).prefix = libxml2_sys::xmlStrdup((*original_namespace).prefix);
            libxml2_sys::xmlNewDocNode(
                document_pointer,
                std::ptr::null_mut(),
                (*original_namespace).prefix,
                (*original_namespace).href,
            )
        } else {
            libxml2_sys::xmlNewDocNode(
                document_pointer,
                std::ptr::null_mut(),
                c"xmlns".as_ptr().cast(),
                (*original_namespace).href,
            )
        };
        (*fake_node).type_ = libxml2_sys::XML_NAMESPACE_DECL;
        (*fake_node).parent = parent_node;
        (*fake_node).ns = fake_namespace;
        fake_node
    };
    let fake_value = create_node_value(
        native_context,
        fake_node,
        parent_object.as_ref().or(Some(creator_object)),
    )?;
    if let PhpValue::Object(fake_handle) = &fake_value
        && let Some(fake_object) = DomObject::find_dom_object(fake_handle)
    {
        *fake_object.read_payload().parent_object.borrow_mut() = Some(parent_handle.clone());
    }
    Ok(fake_value)
}

// ---- PHP functions (xpath_callbacks.c) ----

/// What a node-set argument becomes (php-src's
/// `php_dom_xpath_nodeset_evaluation_mode`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum NodeSetMode {
    ToString,
    ToNodeSet,
}

/// Where the called function is looked up.
enum CallbackTarget {
    /// `php:function()`: the name is the first argument.
    PhpNamespace,
    /// A function of `registerPhpFunctionNS()`.
    CustomNamespace,
}

unsafe extern "C" fn run_php_function_string(
    parser_context: *mut xmlXPathParserContext,
    argument_count: c_int,
) {
    call_xpath_callback(
        parser_context,
        argument_count,
        NodeSetMode::ToString,
        CallbackTarget::PhpNamespace,
    );
}

unsafe extern "C" fn run_php_function_object(
    parser_context: *mut xmlXPathParserContext,
    argument_count: c_int,
) {
    call_xpath_callback(
        parser_context,
        argument_count,
        NodeSetMode::ToNodeSet,
        CallbackTarget::PhpNamespace,
    );
}

unsafe extern "C" fn run_custom_function(
    parser_context: *mut xmlXPathParserContext,
    argument_count: c_int,
) {
    call_xpath_callback(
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

/// The `DOMXPath` running an evaluation (php-src's
/// `dom_xpath_ext_fetch_intern()`).
fn find_running_xpath(parser_context: *mut xmlXPathParserContext) -> Option<DomObject> {
    // SAFETY: the user data is the object id set by the constructor.
    let object_id =
        unsafe { libxml2_sys::nphp_xpath_parser_get_user_data(parser_context) } as usize;
    if object_id == 0 || object_id > u32::MAX as usize {
        return None;
    }
    let object_handle = find_live_object(object_id as u32)?;
    DomObject::find_dom_object(&object_handle)
}

fn call_xpath_callback(
    parser_context: *mut xmlXPathParserContext,
    argument_count: c_int,
    node_set_mode: NodeSetMode,
    callback_target: CallbackTarget,
) {
    let call_outcome = nphp_ext_libxml::with_active_context(|native_context| {
        let Some(xpath_object) = find_running_xpath(parser_context) else {
            clean_argument_stack(parser_context, argument_count);
            return;
        };
        let call_result = match callback_target {
            CallbackTarget::PhpNamespace => call_php_namespace(
                native_context,
                &xpath_object,
                parser_context,
                argument_count,
                node_set_mode,
            ),
            CallbackTarget::CustomNamespace => call_custom_namespace(
                native_context,
                &xpath_object,
                parser_context,
                argument_count,
                node_set_mode,
            ),
        };
        if let Err(native_error) = call_result {
            nphp_ext_libxml::keep_callback_error(native_context, native_error);
            push_sentinel_value(parser_context);
        }
    });
    if call_outcome.is_none() {
        clean_argument_stack(parser_context, argument_count);
    }
}

/// php-src's `php_dom_xpath_callback_fetch_args()`.
fn fetch_callback_arguments(
    native_context: &mut dyn NativeContext,
    xpath_object: &DomObject,
    parser_context: *mut xmlXPathParserContext,
    parameter_count: usize,
    node_set_mode: NodeSetMode,
) -> Result<Vec<PhpValue>, NativeError> {
    let mut argument_items = vec![PhpValue::Null; parameter_count];
    for parameter_index in (0..parameter_count).rev() {
        // SAFETY: popping the evaluation's own stack, which holds at
        // least `parameter_count` values.
        let popped_value = unsafe { libxml2_sys::nphp_xpath_pop_value(parser_context) };
        if popped_value.is_null() {
            continue;
        }
        let popped_handle = ResultHandle {
            result_pointer: popped_value,
        };
        // SAFETY: a live XPath value.
        let argument_value = unsafe {
            match libxml2_sys::nphp_xpath_object_type(popped_value) {
                libxml2_sys::XPATH_STRING => PhpValue::String(PhpString::from(read_text(
                    libxml2_sys::nphp_xpath_object_string(popped_value),
                ))),
                libxml2_sys::XPATH_BOOLEAN => {
                    PhpValue::Bool(libxml2_sys::nphp_xpath_object_bool(popped_value) != 0)
                }
                libxml2_sys::XPATH_NUMBER => {
                    PhpValue::Float(libxml2_sys::nphp_xpath_object_float(popped_value))
                }
                libxml2_sys::XPATH_NODESET if node_set_mode == NodeSetMode::ToNodeSet => {
                    let node_set = libxml2_sys::nphp_xpath_object_nodeset(popped_value);
                    let node_count = libxml2_sys::nphp_nodeset_count(node_set);
                    let mut node_array = PhpArray::create_empty();
                    for node_index in 0..node_count {
                        let item_node = libxml2_sys::nphp_nodeset_item(node_set, node_index);
                        let item_value =
                            create_result_value(native_context, xpath_object, item_node)?;
                        let _ = node_array.push_value(item_value);
                    }
                    PhpValue::Array(node_array)
                }
                _ => PhpValue::String(PhpString::from(
                    take_text(libxml2_sys::xmlXPathCastToString(popped_value)).unwrap_or_default(),
                )),
            }
        };
        drop(popped_handle);
        argument_items[parameter_index] = argument_value;
    }
    Ok(argument_items)
}

/// php-src's `php_dom_xpath_callback_cleanup_args()`: arguments holding
/// objects stay alive with the `DOMXPath`.
fn keep_callback_arguments(xpath_object: &DomObject, argument_items: Vec<PhpValue>) {
    let kept_items: Vec<PhpValue> = argument_items
        .into_iter()
        .filter(|argument_value| matches!(argument_value, PhpValue::Object(_) | PhpValue::Array(_)))
        .collect();
    if !kept_items.is_empty() {
        update_xpath_state(xpath_object, |xpath_state| {
            xpath_state.node_items.extend(kept_items)
        });
    }
}

/// php-src's `php_dom_xpath_callbacks_call_php_ns()`.
fn call_php_namespace(
    native_context: &mut dyn NativeContext,
    xpath_object: &DomObject,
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
    let argument_items = fetch_callback_arguments(
        native_context,
        xpath_object,
        parser_context,
        parameter_count,
        node_set_mode,
    )?;
    // SAFETY: the last value on the stack is the function's name.
    let name_value = unsafe { libxml2_sys::nphp_xpath_pop_value(parser_context) };
    let name_handle = ResultHandle {
        result_pointer: name_value,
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
        let function_name = read_text(name_pointer).to_vec();
        let php_namespace = xpath_object
            .read_payload()
            .xpath_state
            .borrow()
            .as_ref()
            .and_then(|xpath_state| xpath_state.php_namespace.clone());
        dispatch_callback(
            native_context,
            xpath_object,
            php_namespace.as_ref(),
            parser_context,
            argument_items.clone(),
            &function_name,
        )
    };
    drop(name_handle);
    keep_callback_arguments(xpath_object, argument_items);
    call_result
}

/// php-src's `php_dom_xpath_callbacks_call_custom_ns()`.
fn call_custom_namespace(
    native_context: &mut dyn NativeContext,
    xpath_object: &DomObject,
    parser_context: *mut xmlXPathParserContext,
    argument_count: c_int,
    node_set_mode: NodeSetMode,
) -> Result<(), NativeError> {
    let argument_items = fetch_callback_arguments(
        native_context,
        xpath_object,
        parser_context,
        argument_count.max(0) as usize,
        node_set_mode,
    )?;
    // SAFETY: the function being called, set by libxml2.
    let (namespace_bytes, function_name) = unsafe {
        (
            read_text(libxml2_sys::nphp_xpath_parser_get_function_uri(
                parser_context,
            ))
            .to_vec(),
            read_text(libxml2_sys::nphp_xpath_parser_get_function_name(
                parser_context,
            ))
            .to_vec(),
        )
    };
    let callback_namespace = xpath_object
        .read_payload()
        .xpath_state
        .borrow()
        .as_ref()
        .and_then(|xpath_state| {
            xpath_state
                .namespace_items
                .iter()
                .find(|(registered_namespace, _)| *registered_namespace == namespace_bytes)
                .map(|(_, callback_namespace)| callback_namespace.clone())
        });
    let call_result = dispatch_callback(
        native_context,
        xpath_object,
        callback_namespace.as_ref(),
        parser_context,
        argument_items.clone(),
        &function_name,
    );
    keep_callback_arguments(xpath_object, argument_items);
    call_result
}

/// php-src's `php_dom_xpath_callback_dispatch()`.
fn dispatch_callback(
    native_context: &mut dyn NativeContext,
    xpath_object: &DomObject,
    callback_namespace: Option<&CallbackNamespace>,
    parser_context: *mut xmlXPathParserContext,
    argument_items: Vec<PhpValue>,
    function_name: &[u8],
) -> Result<(), NativeError> {
    if nphp_ext_libxml::has_pending_exception(native_context) {
        return Err(NativeError::create_throw("Error", ""));
    }
    let Some(callback_namespace) = callback_namespace.filter(|callback_namespace| {
        callback_namespace.callback_mode != CallbackMode::NothingRegistered
    }) else {
        return Err(NativeError::create_throw(
            "Error",
            "No callbacks were registered",
        ));
    };
    let returned_value = if callback_namespace.callback_mode == CallbackMode::AnyFunction {
        native_context.call_value(
            &PhpValue::String(PhpString::from(function_name)),
            argument_items,
        )?
    } else {
        match callback_namespace
            .function_items
            .iter()
            .find(|(registered_name, _)| registered_name.as_slice() == function_name)
        {
            Some((_, callable_value)) => {
                native_context.call_value(callable_value, argument_items)?
            }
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
    let returned_value = returned_value.resolve_reference();
    let pushed_value = match &returned_value {
        PhpValue::Object(object_handle)
            if native_context.is_instance_of(object_handle, "DOMNode") =>
        {
            let node_pointer = DomObject::find_dom_object(object_handle)
                .map_or(std::ptr::null_mut(), |dom_object| dom_object.get_node());
            update_xpath_state(xpath_object, |xpath_state| {
                xpath_state.node_items.push(returned_value.clone())
            });
            // SAFETY: a live node, kept alive with the `DOMXPath`.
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
            let value_c = make_c_text(value_text.get_byte_slice());
            // SAFETY: plain libxml2 call.
            unsafe { libxml2_sys::xmlXPathNewString(value_c.as_ptr().cast()) }
        }
    };
    // SAFETY: pushing on the evaluation's own stack.
    unsafe { libxml2_sys::nphp_xpath_push_value(parser_context, pushed_value) };
    Ok(())
}

/// php-src's `php_dom_xpath_is_callback_name_valid()`.
fn is_callback_name_valid(name_bytes: &[u8], should_check_ncname: bool) -> bool {
    if name_bytes.is_empty() || name_bytes.contains(&0) {
        return false;
    }
    if should_check_ncname {
        let name_c = make_c_text(name_bytes);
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

pub(crate) fn run_xpath_register_php_functions(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let restrict_value = native_context.read_argument(0).resolve_reference();
    let xpath_object = read_this_object(native_context)?;
    let mut php_namespace = xpath_object
        .read_payload()
        .xpath_state
        .borrow()
        .as_ref()
        .and_then(|xpath_state| xpath_state.php_namespace.clone())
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
                        "restrict",
                        &format!(
                            "must be an array with valid callbacks as values, {}",
                            describe_callable_error(&entry_value)
                        ),
                    ));
                    break;
                }
                let function_name = match entry_key {
                    nphp_ext_api::ArrayKey::String(key_text) => key_text.get_byte_slice().to_vec(),
                    nphp_ext_api::ArrayKey::Int(_) => {
                        match native_context.convert_to_string(&entry_value) {
                            Ok(name_text) => name_text.get_byte_slice().to_vec(),
                            Err(native_error) => {
                                update_result = Err(native_error);
                                break;
                            }
                        }
                    }
                };
                if !is_callback_name_valid(&function_name, false) {
                    update_result = Err(native_context.create_argument_error(
                        "ValueError",
                        1,
                        "restrict",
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
                    "restrict",
                    "must be a valid callback name",
                ))
            } else if !native_context.check_callable(&restrict_value) {
                Err(native_context.create_argument_error(
                    "TypeError",
                    1,
                    "restrict",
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
    update_xpath_state(&xpath_object, |xpath_state| {
        xpath_state.php_namespace = Some(php_namespace);
    });
    update_result.map(|()| PhpValue::Null)
}

pub(crate) fn run_xpath_register_php_function_ns(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let namespace_uri = native_context.read_string_argument(0);
    let function_name = native_context.read_string_argument(1);
    let callable_value = native_context.read_argument(2).resolve_reference();
    if namespace_uri.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "namespaceURI",
            "must not contain any null bytes",
        ));
    }
    if function_name.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "name",
            "must not contain any null bytes",
        ));
    }
    if namespace_uri.get_byte_slice() == PHP_XPATH_NAMESPACE {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "namespaceURI",
            "must not be \"http://php.net/xpath\" because it is reserved by PHP",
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
    let xpath_object = read_this_object(native_context)?;
    let namespace_bytes = namespace_uri.get_byte_slice().to_vec();
    update_xpath_state(&xpath_object, |xpath_state| {
        let namespace_index = match xpath_state
            .namespace_items
            .iter()
            .position(|(registered_namespace, _)| *registered_namespace == namespace_bytes)
        {
            Some(namespace_index) => namespace_index,
            None => {
                xpath_state.namespace_items.push((
                    namespace_bytes.clone(),
                    CallbackNamespace::create_namespace(),
                ));
                xpath_state.namespace_items.len() - 1
            }
        };
        let callback_namespace = &mut xpath_state.namespace_items[namespace_index].1;
        callback_namespace.update_function(function_name.get_byte_slice().to_vec(), callable_value);
        callback_namespace.callback_mode = CallbackMode::RegisteredOnly;
    });
    let context_pointer = read_context_pointer(&xpath_object);
    if !context_pointer.is_null() {
        let name_c = make_c_text(function_name.get_byte_slice());
        let namespace_c = make_c_text(namespace_uri.get_byte_slice());
        // SAFETY: a live context; the callback lives as long as the program.
        unsafe {
            libxml2_sys::xmlXPathRegisterFuncNS(
                context_pointer,
                name_c.as_ptr().cast(),
                namespace_c.as_ptr().cast(),
                Some(run_custom_function),
            );
        }
    }
    Ok(PhpValue::Null)
}

/// `DOMXPath::quote()`: a string literal for an expression, with
/// `concat()` when it holds both kinds of quotes.
pub(crate) fn run_xpath_quote(native_context: &mut dyn NativeContext) -> NativeResult {
    let input_text = native_context.read_string_argument(0);
    let input_bytes = input_text.get_byte_slice();
    if input_bytes.contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "str",
            "must not contain any null bytes",
        ));
    }
    let mut output_bytes = Vec::with_capacity(input_bytes.len() + 2);
    if !input_bytes.contains(&b'\'') {
        output_bytes.push(b'\'');
        output_bytes.extend_from_slice(input_bytes);
        output_bytes.push(b'\'');
    } else if !input_bytes.contains(&b'"') {
        output_bytes.push(b'"');
        output_bytes.extend_from_slice(input_bytes);
        output_bytes.push(b'"');
    } else {
        output_bytes.extend_from_slice(b"concat(");
        let mut byte_offset = 0;
        while byte_offset < input_bytes.len() {
            let remaining_bytes = &input_bytes[byte_offset..];
            let single_distance = remaining_bytes
                .iter()
                .position(|input_byte| *input_byte == b'\'')
                .unwrap_or(remaining_bytes.len());
            let double_distance = remaining_bytes
                .iter()
                .position(|input_byte| *input_byte == b'"')
                .unwrap_or(remaining_bytes.len());
            let chunk_length = single_distance.max(double_distance);
            let quote_byte = if single_distance > double_distance {
                b'\''
            } else {
                b'"'
            };
            output_bytes.push(quote_byte);
            output_bytes.extend_from_slice(&remaining_bytes[..chunk_length]);
            output_bytes.push(quote_byte);
            output_bytes.push(b',');
            byte_offset += chunk_length;
        }
        if let Some(last_byte) = output_bytes.last_mut() {
            *last_byte = b')';
        }
    }
    Ok(PhpValue::String(PhpString::from(output_bytes)))
}
