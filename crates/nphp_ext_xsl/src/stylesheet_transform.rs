//! `XSLTProcessor::importStylesheet()` and the transformations, ported
//! from php-src's `ext/xsl/xsltprocessor.c`.
//!
//! The stylesheet is a copy of the document of the object passed in (the
//! compiled stylesheet owns it); the document to transform is used in
//! place, or copied when the stylesheet uses keys. Everything libxslt does
//! runs inside `nphp_ext_libxml::run_libxml_operation`, so its messages
//! become PHP warnings (or `LibXMLError`s) and the stylesheet's PHP
//! functions can run.

use std::ffi::{c_int, c_void};
use std::rc::Rc;

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, ObjectHandle, PhpString,
    PhpValue,
};
use nphp_ext_libxml::DocumentHolder;
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlDoc, xmlNode};
use nphp_libxslt_sys as libxslt_sys;

use crate::php_callback::register_namespaced_functions;
use crate::processor_state::{
    StylesheetHandle, read_processor_property, read_this_processor, update_processor_state,
};

/// The XSLT namespace (`XSLT_NAMESPACE`).
const XSLT_NAMESPACE_URI: &[u8] = b"http://www.w3.org/1999/XSL/Transform";
/// The namespace of `xmlns` attributes.
const XMLNS_NAMESPACE_URI: &[u8] = b"http://www.w3.org/2000/xmlns/";

/// php-src's `XSL_SECPREF_*` flags and the libxslt options they forbid.
const SECURITY_OPTION_ITEMS: &[(i64, c_int)] = &[
    (2, libxslt_sys::XSLT_SECPREF_READ_FILE),
    (4, libxslt_sys::XSLT_SECPREF_WRITE_FILE),
    (8, libxslt_sys::XSLT_SECPREF_CREATE_DIRECTORY),
    (16, libxslt_sys::XSLT_SECPREF_READ_NETWORK),
    (32, libxslt_sys::XSLT_SECPREF_WRITE_NETWORK),
];

/// Ends a handler that ran libxml2 code: an exception PHP code threw
/// inside a callback replaces the result.
fn finish_libxml_call(
    native_context: &mut dyn NativeContext,
    call_result: NativeResult,
) -> NativeResult {
    match nphp_ext_libxml::take_callback_error(native_context) {
        Some(native_error) => Err(native_error),
        None => call_result,
    }
}

/// The node of a DOM or SimpleXML argument, or "must be a valid XML
/// node".
fn read_node_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> Result<(ObjectHandle, *mut xmlNode), NativeError> {
    let object_handle = match native_context
        .read_argument(parameter_index)
        .resolve_reference()
    {
        PhpValue::Object(object_handle) => object_handle,
        _ => {
            return Err(native_context.create_argument_error(
                "TypeError",
                parameter_index + 1,
                parameter_name,
                "must be a valid XML node",
            ));
        }
    };
    match nphp_ext_libxml::import_object_node(&object_handle)? {
        Some(node_pointer) => Ok((object_handle, node_pointer)),
        None => Err(native_context.create_argument_error(
            "TypeError",
            parameter_index + 1,
            parameter_name,
            "must be a valid XML node",
        )),
    }
}

/// php-src's `xsl_add_ns_defs()`: the `xmlns` attributes of a document
/// of the spec-compliant DOM become namespace declarations libxslt sees.
///
/// # Safety
/// `document_pointer` is a live document nothing else uses.
unsafe fn add_namespace_definitions(document_pointer: *mut xmlDoc) {
    let base_node = document_pointer.cast::<xmlNode>();
    // SAFETY: a walk of the live tree, as the caller promises.
    unsafe {
        let mut current_node = (*base_node).children;
        while !current_node.is_null() {
            if (*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE {
                let mut attribute_pointer = (*current_node).properties;
                while !attribute_pointer.is_null() {
                    let attribute_namespace = (*attribute_pointer).ns;
                    if !attribute_namespace.is_null()
                        && libxml2_sys::read_xml_bytes((*attribute_namespace).href)
                            == XMLNS_NAMESPACE_URI
                    {
                        let value_bytes = nphp_ext_libxml::read_attribute_value(attribute_pointer);
                        let value_c = nphp_ext_libxml::make_c_string(&value_bytes);
                        let new_namespace =
                            libxml2_sys::nphp_xml_malloc(std::mem::size_of::<libxml2_sys::xmlNs>())
                                .cast::<libxml2_sys::xmlNs>();
                        if new_namespace.is_null() {
                            return;
                        }
                        std::ptr::write_bytes(new_namespace, 0, 1);
                        (*new_namespace).type_ = libxml2_sys::XML_NAMESPACE_DECL;
                        (*new_namespace).href = libxml2_sys::xmlStrdup(value_c.as_ptr().cast());
                        (*new_namespace).prefix = if (*attribute_namespace).prefix.is_null() {
                            std::ptr::null()
                        } else {
                            libxml2_sys::xmlStrdup((*attribute_pointer).name)
                        };
                        (*new_namespace).next = (*current_node).nsDef;
                        (*current_node).nsDef = new_namespace;
                    }
                    attribute_pointer = (*attribute_pointer).next;
                }
            }
            current_node = next_in_tree_order(current_node, base_node);
        }
    }
}

/// php-src's `php_dom_next_in_tree_order()`.
///
/// # Safety
/// Both nodes are live, `current_node` inside `base_node`'s tree.
unsafe fn next_in_tree_order(current_node: *mut xmlNode, base_node: *mut xmlNode) -> *mut xmlNode {
    // SAFETY: as the caller promises.
    unsafe {
        if (*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE
            && !(*current_node).children.is_null()
        {
            return (*current_node).children;
        }
        let mut walk_node = current_node;
        while !walk_node.is_null() && walk_node != base_node {
            if !(*walk_node).next.is_null() {
                return (*walk_node).next;
            }
            walk_node = (*walk_node).parent;
        }
        std::ptr::null_mut()
    }
}

/// Whether the stylesheet's top level has an `xsl:key` (php-src's check
/// in importStylesheet()).
///
/// # Safety
/// `document_pointer` is a live document.
unsafe fn has_key_element(document_pointer: *mut xmlDoc) -> bool {
    // SAFETY: a walk of the live tree.
    unsafe {
        let root_node = libxml2_sys::xmlDocGetRootElement(document_pointer);
        if root_node.is_null() {
            return false;
        }
        let mut child_node = (*root_node).children;
        while !child_node.is_null() {
            if (*child_node).type_ == libxml2_sys::XML_ELEMENT_NODE
                && !(*child_node).ns.is_null()
                && libxml2_sys::read_xml_bytes((*child_node).name) == b"key"
                && libxml2_sys::read_xml_bytes((*(*child_node).ns).href) == XSLT_NAMESPACE_URI
            {
                return true;
            }
            child_node = (*child_node).next;
        }
        false
    }
}

pub(crate) fn run_import_stylesheet(native_context: &mut dyn NativeContext) -> NativeResult {
    let processor_object = read_this_processor(native_context)?;
    let is_transforming = update_processor_state(&processor_object, |processor_state| {
        processor_state.transform_depth > 0
    })
    .unwrap_or(false);
    if is_transforming {
        return Err(NativeError::create_throw(
            "Error",
            "Cannot call XSLTProcessor::importStylesheet() while a transformation is in progress",
        ));
    }
    let (stylesheet_object, node_pointer) = read_node_argument(native_context, 0, "stylesheet")?;
    // SAFETY: a node its object keeps alive.
    let source_document = unsafe { (*node_pointer).doc };
    if source_document.is_null() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "stylesheet",
            "must be part of a document",
        ));
    }
    let is_modern = native_context.is_instance_of(&stylesheet_object, "Dom\\Node");
    crate::initialize_libxslt();
    // php-src clones the document object: libxslt changes the tree and
    // owns it from now on.
    let stylesheet_pointer = nphp_ext_libxml::run_libxml_operation(native_context, || {
        // SAFETY: a copy of a live document, which the compiled
        // stylesheet takes over (or which is freed when compiling fails).
        unsafe {
            let copied_document = libxml2_sys::xmlCopyDoc(source_document, 1);
            if copied_document.is_null() {
                return std::ptr::null_mut();
            }
            if is_modern {
                add_namespace_definitions(copied_document);
            }
            let stylesheet_pointer = libxslt_sys::nphp_xslt_parse_stylesheet(copied_document);
            if stylesheet_pointer.is_null() {
                libxml2_sys::xmlFreeDoc(copied_document);
            }
            stylesheet_pointer
        }
    });
    if stylesheet_pointer.is_null() {
        return finish_libxml_call(native_context, Ok(PhpValue::Bool(false)));
    }
    let stylesheet_handle = StylesheetHandle { stylesheet_pointer };
    let clone_result = read_processor_property(native_context, &processor_object, "cloneDocument");
    let should_clone = match &clone_result {
        Ok(clone_value) => native_context.convert_to_bool(clone_value),
        Err(_) => false,
    };
    let has_keys = should_clone || {
        // SAFETY: the stylesheet's own document.
        unsafe {
            has_key_element(libxslt_sys::nphp_xslt_stylesheet_get_document(
                stylesheet_pointer,
            ))
        }
    };
    let old_handle = update_processor_state(&processor_object, |processor_state| {
        if has_keys {
            processor_state.has_keys = true;
        }
        processor_state.stylesheet_handle.replace(stylesheet_handle)
    });
    drop(old_handle);
    let import_result = clone_result.map(|_| PhpValue::Bool(true));
    finish_libxml_call(native_context, import_result)
}

/// Frees a transformation context and its security preferences.
struct TransformGuard {
    transform_context: *mut libxslt_sys::xsltTransformContext,
    security_prefs: *mut libxslt_sys::xsltSecurityPrefs,
}

impl Drop for TransformGuard {
    fn drop(&mut self) {
        // SAFETY: both are owned here and freed once, the context first.
        unsafe {
            if !self.transform_context.is_null() {
                libxslt_sys::xsltFreeTransformContext(self.transform_context);
            }
            if !self.security_prefs.is_null() {
                libxslt_sys::xsltFreeSecurityPrefs(self.security_prefs);
            }
        }
    }
}

/// A result document, freed unless handed over.
struct ResultDocument {
    document_pointer: *mut xmlDoc,
}

impl ResultDocument {
    fn take_document(mut self) -> *mut xmlDoc {
        std::mem::replace(&mut self.document_pointer, std::ptr::null_mut())
    }
}

impl Drop for ResultDocument {
    fn drop(&mut self) {
        if !self.document_pointer.is_null() {
            // SAFETY: a result document nothing else owns.
            unsafe { libxml2_sys::xmlFreeDoc(self.document_pointer) };
        }
    }
}

/// What a transformation needs of the processor, read before it starts.
struct TransformSetting {
    stylesheet_pointer: *mut libxslt_sys::xsltStylesheet,
    has_keys: bool,
    parameter_items: Vec<(Vec<u8>, PhpString)>,
    security_prefs: i64,
    profiling_path: Option<PhpString>,
    function_items: Vec<(Vec<u8>, Vec<u8>)>,
}

/// php-src's `php_xsl_apply_stylesheet()`: the result document, `None`
/// when the transformation failed; the input's object too.
fn apply_stylesheet(
    native_context: &mut dyn NativeContext,
    processor_object: &ObjectHandle,
) -> Result<(ObjectHandle, Option<ResultDocument>), NativeError> {
    let (input_object, node_pointer) = read_node_argument(native_context, 0, "document")?;
    // SAFETY: a node its object keeps alive.
    let input_document = unsafe { (*node_pointer).doc };
    if input_document.is_null() {
        return Err(native_context.create_argument_error(
            "TypeError",
            1,
            "document",
            "must be a valid XML node",
        ));
    }
    let transform_setting = update_processor_state(processor_object, |processor_state| {
        processor_state
            .stylesheet_handle
            .as_ref()
            .map(|stylesheet_handle| TransformSetting {
                stylesheet_pointer: stylesheet_handle.stylesheet_pointer,
                has_keys: processor_state.has_keys,
                parameter_items: processor_state.parameter_items.clone(),
                security_prefs: processor_state.security_prefs,
                profiling_path: processor_state.profiling_path.clone(),
                function_items: processor_state
                    .callback_registry
                    .list_namespaced_function_items(),
            })
    })
    .flatten();
    let Some(transform_setting) = transform_setting else {
        return Err(NativeError::create_throw(
            "Error",
            format!(
                "{}() can only be called after a stylesheet has been imported",
                native_context.get_function_name()
            ),
        ));
    };
    update_processor_state(processor_object, |processor_state| {
        processor_state.transform_depth += 1;
    });
    let apply_result = run_transformation(
        native_context,
        processor_object,
        input_document,
        transform_setting,
    );
    let node_items = update_processor_state(processor_object, |processor_state| {
        processor_state.transform_depth = processor_state.transform_depth.saturating_sub(1);
        processor_state.callback_registry.take_node_items()
    })
    .unwrap_or_default();
    drop(node_items);
    Ok((input_object, apply_result))
}

fn run_transformation(
    native_context: &mut dyn NativeContext,
    processor_object: &ObjectHandle,
    input_document: *mut xmlDoc,
    transform_setting: TransformSetting,
) -> Option<ResultDocument> {
    // The document transformed: the input's own, or a copy (held here,
    // and by the objects of its nodes PHP functions get).
    let document_holder: Rc<DocumentHolder> = if transform_setting.has_keys {
        // SAFETY: a copy of a live document, owned by the new holder.
        let copied_document = unsafe { libxml2_sys::xmlCopyDoc(input_document, 1) };
        if copied_document.is_null() {
            return None;
        }
        DocumentHolder::create_holder(copied_document)
    } else {
        DocumentHolder::find_or_create_holder(input_document)
    };
    let transformed_document = document_holder.document_pointer.get();
    // php-src reads these with zend_std_read_property(): an unset typed
    // property throws, and the transformation goes on with false.
    let is_xinclude = match read_processor_property(native_context, processor_object, "doXInclude")
    {
        Ok(xinclude_value) => native_context.convert_to_bool(&xinclude_value),
        Err(native_error) => {
            nphp_ext_libxml::keep_callback_error(native_context, native_error);
            false
        }
    };
    let max_template_depth =
        match processor_object.read_property(&PhpString::from("maxTemplateDepth")) {
            Some(PhpValue::Int(int_value)) => int_value,
            _ => 3000,
        };
    let max_template_vars =
        match processor_object.read_property(&PhpString::from("maxTemplateVars")) {
            Some(PhpValue::Int(int_value)) => int_value,
            _ => 15000,
        };
    let profiling_c = transform_setting
        .profiling_path
        .as_ref()
        .map(|profiling_path| nphp_ext_libxml::make_c_string(profiling_path.get_byte_slice()));
    let processor_id = processor_object.get_object_id() as usize;
    let mut failed_parameter = None;
    let mut is_security_failed = false;
    let result_pointer = nphp_ext_libxml::run_libxml_operation(native_context, || {
        // SAFETY: the stylesheet and document live through the call (the
        // processor refuses a new stylesheet meanwhile, the holder keeps
        // the document); the context is freed by the guard.
        unsafe {
            let transform_context = libxslt_sys::xsltNewTransformContext(
                transform_setting.stylesheet_pointer,
                transformed_document,
            );
            if transform_context.is_null() {
                return std::ptr::null_mut();
            }
            let mut transform_guard = TransformGuard {
                transform_context,
                security_prefs: std::ptr::null_mut(),
            };
            libxslt_sys::nphp_xslt_context_set_private(
                transform_context,
                processor_id as *mut c_void,
            );
            for (parameter_name, parameter_value) in &transform_setting.parameter_items {
                let name_c = nphp_ext_libxml::make_c_string(parameter_name);
                let value_c = nphp_ext_libxml::make_c_string(parameter_value.get_byte_slice());
                let quote_status = libxslt_sys::xsltQuoteOneUserParam(
                    transform_context,
                    name_c.as_ptr().cast(),
                    value_c.as_ptr().cast(),
                );
                if quote_status < 0 {
                    failed_parameter = Some(parameter_name.clone());
                    break;
                }
            }
            libxslt_sys::nphp_xslt_context_set_options(
                transform_context,
                is_xinclude as c_int,
                max_template_depth as std::ffi::c_long,
                max_template_vars as std::ffi::c_long,
            );
            if transform_setting.security_prefs != 0 {
                let security_prefs = libxslt_sys::xsltNewSecurityPrefs();
                transform_guard.security_prefs = security_prefs;
                for (pref_flag, security_option) in SECURITY_OPTION_ITEMS {
                    if transform_setting.security_prefs & pref_flag != 0
                        && libxslt_sys::xsltSetSecurityPrefs(
                            security_prefs,
                            *security_option,
                            Some(libxslt_sys::xsltSecurityForbid),
                        ) != 0
                    {
                        is_security_failed = true;
                    }
                }
                if libxslt_sys::xsltSetCtxtSecurityPrefs(security_prefs, transform_context) != 0 {
                    is_security_failed = true;
                }
            }
            register_namespaced_functions(transform_context, &transform_setting.function_items);
            if is_security_failed {
                return std::ptr::null_mut();
            }
            libxslt_sys::nphp_xslt_apply_stylesheet(
                transform_setting.stylesheet_pointer,
                transformed_document,
                transform_context,
                profiling_c
                    .as_ref()
                    .map_or(std::ptr::null(), |profiling_c| profiling_c.as_ptr()),
            )
        }
    });
    if let Some(parameter_name) = failed_parameter {
        native_context.report_warning(&format!(
            "Could not apply parameter \"{}\"",
            String::from_utf8_lossy(&parameter_name)
        ));
    }
    if is_security_failed {
        native_context.report_warning(
            "Can't set libxslt security properties, not doing transformation for security reasons",
        );
    }
    drop(document_holder);
    (!result_pointer.is_null()).then_some(ResultDocument {
        document_pointer: result_pointer,
    })
}

/// Whether `class_name` is `ancestor_name` or derives from it.
fn is_class_derived(
    native_context: &mut dyn NativeContext,
    class_name: &str,
    ancestor_name: &str,
) -> bool {
    if class_name.eq_ignore_ascii_case(ancestor_name) {
        return true;
    }
    native_context
        .get_engine_inspector()
        .find_class_relation(class_name)
        .is_some_and(|class_relation| {
            class_relation
                .parent_name_items
                .iter()
                .chain(class_relation.interface_name_items.iter())
                .any(|related_name| {
                    related_name
                        .get_byte_slice()
                        .eq_ignore_ascii_case(ancestor_name.as_bytes())
                })
        })
}

pub(crate) fn run_transform_to_doc(native_context: &mut dyn NativeContext) -> NativeResult {
    let processor_object = read_this_processor(native_context)?;
    // php-src's "C!": the class must exist.
    let return_class = match native_context.read_argument(1).resolve_reference() {
        PhpValue::String(class_text) => {
            let class_name = class_text.convert_to_lossy_text();
            match native_context.find_class_name(&class_name, true) {
                Some(found_name) => Some(found_name.convert_to_lossy_text()),
                None => {
                    if let Some(native_error) = nphp_ext_libxml::take_callback_error(native_context)
                    {
                        return Err(native_error);
                    }
                    return Err(native_context.create_argument_error(
                        "TypeError",
                        2,
                        "returnClass",
                        &format!("must be a valid class name or null, {class_name} given"),
                    ));
                }
            }
        }
        _ => None,
    };
    let (input_object, result_document) = apply_stylesheet(native_context, &processor_object)?;
    let Some(result_document) = result_document else {
        return finish_libxml_call(native_context, Ok(PhpValue::Bool(false)));
    };
    if let Some(error_value) = nphp_ext_libxml::take_callback_error(native_context) {
        return Err(error_value);
    }
    let Some(return_class) = return_class else {
        let document_pointer = result_document.take_document();
        return match nphp_ext_libxml::wrap_libxml_node(native_context, document_pointer.cast()) {
            Some(wrap_result) => wrap_result,
            None => {
                // SAFETY: the result nothing took over.
                unsafe { libxml2_sys::xmlFreeDoc(document_pointer) };
                Err(NativeError::create_throw(
                    "Error",
                    "XSLTProcessor::transformToDoc() needs the dom extension",
                ))
            }
        };
    };
    let input_class = input_object.get_display_class_name();
    let root_class = native_context
        .get_engine_inspector()
        .find_class_relation(&input_class)
        .and_then(|class_relation| class_relation.parent_name_items.last().cloned())
        .map_or_else(
            || input_class.clone(),
            |root_name| root_name.convert_to_lossy_text(),
        );
    if !is_class_derived(native_context, &return_class, &root_class) {
        drop(result_document);
        return Err(native_context.create_argument_error(
            "TypeError",
            2,
            "returnClass",
            &format!("must be a class name compatible with {input_class}, {return_class} given"),
        ));
    }
    let result_object = native_context.create_bare_object(&return_class)?;
    let document_pointer = result_document.take_document();
    if nphp_ext_libxml::attach_object_node(&result_object, document_pointer.cast()) {
        return Ok(PhpValue::Object(result_object));
    }
    // SAFETY: the result nothing took over.
    unsafe { libxml2_sys::xmlFreeDoc(document_pointer) };
    Err(NativeError::create_throw(
        "Error",
        format!("XSLTProcessor::transformToDoc() can't make a {return_class} yet"),
    ))
}

pub(crate) fn run_transform_to_uri(native_context: &mut dyn NativeContext) -> NativeResult {
    let processor_object = read_this_processor(native_context)?;
    let uri_text = crate::processor_state::read_path_argument(native_context, 1, "uri")?;
    let (_, result_document) = apply_stylesheet(native_context, &processor_object)?;
    let mut save_status: c_int = -1;
    if let Some(result_document) = result_document {
        let stylesheet_pointer = update_processor_state(&processor_object, |processor_state| {
            processor_state
                .stylesheet_handle
                .as_ref()
                .map(|stylesheet_handle| stylesheet_handle.stylesheet_pointer)
        })
        .flatten();
        if let Some(stylesheet_pointer) = stylesheet_pointer {
            let uri_c = nphp_ext_libxml::make_c_string(uri_text.get_byte_slice());
            let document_pointer = result_document.document_pointer;
            save_status = nphp_ext_libxml::run_libxml_operation(native_context, || {
                // SAFETY: a live result document and stylesheet.
                unsafe {
                    libxslt_sys::xsltSaveResultToFilename(
                        uri_c.as_ptr(),
                        document_pointer,
                        stylesheet_pointer,
                        0,
                    )
                }
            });
        }
        drop(result_document);
    }
    finish_libxml_call(native_context, Ok(PhpValue::Int(i64::from(save_status))))
}

pub(crate) fn run_transform_to_xml(native_context: &mut dyn NativeContext) -> NativeResult {
    let processor_object = read_this_processor(native_context)?;
    let (_, result_document) = apply_stylesheet(native_context, &processor_object)?;
    let Some(result_document) = result_document else {
        return finish_libxml_call(native_context, Ok(PhpValue::Bool(false)));
    };
    let stylesheet_pointer = update_processor_state(&processor_object, |processor_state| {
        processor_state
            .stylesheet_handle
            .as_ref()
            .map(|stylesheet_handle| stylesheet_handle.stylesheet_pointer)
    })
    .flatten();
    let Some(stylesheet_pointer) = stylesheet_pointer else {
        return finish_libxml_call(native_context, Ok(PhpValue::Bool(false)));
    };
    let document_pointer = result_document.document_pointer;
    let (save_status, output_bytes) = nphp_ext_libxml::run_libxml_operation(native_context, || {
        let mut text_pointer: *mut u8 = std::ptr::null_mut();
        let mut text_length: c_int = 0;
        // SAFETY: a live result document and stylesheet; the text is
        // copied and freed.
        unsafe {
            let save_status = libxslt_sys::xsltSaveResultToString(
                &mut text_pointer,
                &mut text_length,
                document_pointer,
                stylesheet_pointer,
            );
            let output_bytes = if !text_pointer.is_null() && text_length > 0 {
                Some(std::slice::from_raw_parts(text_pointer, text_length as usize).to_vec())
            } else {
                None
            };
            if !text_pointer.is_null() {
                libxml2_sys::nphp_xml_free(text_pointer.cast());
            }
            (save_status, output_bytes)
        }
    });
    drop(result_document);
    let call_result = if save_status < 0 {
        Ok(PhpValue::Bool(false))
    } else {
        Ok(output_bytes.map_or(PhpValue::Null, |output_bytes| {
            PhpValue::String(PhpString::from(output_bytes))
        }))
    };
    finish_libxml_call(native_context, call_result)
}
