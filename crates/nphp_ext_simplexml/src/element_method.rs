//! SimpleXML's functions and the methods of `SimpleXMLElement`, ported
//! from php-src's `simplexml.c`.

use std::ffi::c_int;

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, ObjectHandle,
    PhpArray, PhpString, PhpValue,
};
use nphp_ext_libxml::DocumentHolder;
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlDoc, xmlNode, xmlNs};

use crate::property_access::{build_property_table, make_c_name};
use crate::sxe_object::{
    IterType, SxeObject, create_child_value, create_initialization_error, fill_document_object,
    invalidate_list_cache, make_text_value, move_iteration_forward, read_iteration_key,
    read_node_text, read_this_sxe, rewind_iteration,
};

/// Where a document is read from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SourceKind {
    Memory,
    File,
}

/// php-src's `xmlReadMemory()`/`xmlReadFile()` between
/// `PHP_LIBXML_SANITIZE_GLOBALS` and `PHP_LIBXML_RESTORE_GLOBALS`.
fn read_document(
    native_context: &mut dyn NativeContext,
    source_bytes: &[u8],
    source_kind: SourceKind,
    parse_options: c_int,
) -> Result<*mut xmlDoc, NativeError> {
    let source_c = match source_kind {
        SourceKind::File => Some(make_c_name(source_bytes)),
        SourceKind::Memory => None,
    };
    let document_pointer = nphp_ext_libxml::run_libxml_operation(native_context, || {
        let mut saved_values: [c_int; 6] = [0; 6];
        // SAFETY: plain libxml2 calls; the globals are restored.
        unsafe {
            libxml2_sys::nphp_sanitize_parser_globals(saved_values.as_mut_ptr());
            let document_pointer = match &source_c {
                Some(source_c) => {
                    libxml2_sys::xmlReadFile(source_c.as_ptr(), std::ptr::null(), parse_options)
                }
                None => libxml2_sys::xmlReadMemory(
                    if source_bytes.is_empty() {
                        c"".as_ptr()
                    } else {
                        source_bytes.as_ptr().cast()
                    },
                    source_bytes.len() as c_int,
                    std::ptr::null(),
                    std::ptr::null(),
                    parse_options,
                ),
            };
            libxml2_sys::nphp_restore_parser_globals(saved_values.as_ptr());
            document_pointer
        }
    });
    if let Some(native_error) = nphp_ext_libxml::take_callback_error(native_context) {
        if !document_pointer.is_null() {
            // SAFETY: a document nobody holds yet.
            unsafe { libxml2_sys::xmlFreeDoc(document_pointer) };
        }
        return Err(native_error);
    }
    Ok(document_pointer)
}

/// The class `class_name` names for a load function: `None` (with the
/// `TypeError`) when it isn't `SimpleXMLElement` or a subclass (php-src's
/// `C!` parameter).
fn read_class_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<String, NativeError> {
    let Some(class_text) = native_context.read_optional_string_argument(parameter_index) else {
        return Ok("SimpleXMLElement".to_string());
    };
    let class_name = class_text.convert_to_lossy_text();
    let found_name = native_context.find_class_name(&class_name, true);
    let is_derived = found_name.as_ref().is_some_and(|found_name| {
        let found_text = found_name.convert_to_lossy_text();
        found_text.eq_ignore_ascii_case("SimpleXMLElement")
            || native_context
                .get_engine_inspector()
                .find_class_relation(&found_text)
                .is_some_and(|class_relation| {
                    class_relation.parent_name_items.iter().any(|parent_name| {
                        parent_name
                            .get_byte_slice()
                            .eq_ignore_ascii_case(b"SimpleXMLElement")
                    })
                })
    });
    match found_name {
        Some(found_name) if is_derived => Ok(found_name.convert_to_lossy_text()),
        _ => Err(native_context.create_argument_error(
            "TypeError",
            parameter_index + 1,
            "class_name",
            &format!(
                "must be a class name derived from SimpleXMLElement or null, {class_name} given"
            ),
        )),
    }
}

/// A new object of the class on the document's root element.
fn create_document_object(
    native_context: &mut dyn NativeContext,
    class_name: &str,
    document_pointer: *mut xmlDoc,
    ns_prefix: &[u8],
    is_prefix: bool,
) -> NativeResult {
    let document_holder = DocumentHolder::create_holder(document_pointer);
    let new_object = native_context.create_bare_object(class_name)?;
    if let Some(sxe_object) = SxeObject::find_sxe_object(&new_object) {
        // SAFETY: the new, live document.
        let root_node = unsafe { libxml2_sys::xmlDocGetRootElement(document_pointer) };
        fill_document_object(
            &sxe_object,
            document_holder,
            root_node,
            ns_prefix,
            is_prefix,
        );
    }
    Ok(PhpValue::Object(new_object))
}

/// `simplexml_load_string()` and `simplexml_load_file()`.
fn load_document(native_context: &mut dyn NativeContext, source_kind: SourceKind) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let class_name = read_class_argument(native_context, 1)?;
    let parse_options = native_context.read_int_argument(2);
    let ns_prefix = native_context.read_string_argument(3);
    let is_prefix = native_context.read_bool_argument(4);
    if source_kind == SourceKind::File && source_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "filename",
            "must not contain any null bytes",
        ));
    }
    if source_kind == SourceKind::Memory && source_text.get_length() > i32::MAX as usize {
        return Err(native_context.create_argument_error("ValueError", 1, "data", "is too long"));
    }
    if ns_prefix.get_length() > i32::MAX as usize {
        return Err(native_context.create_argument_error(
            "ValueError",
            4,
            "namespace_or_prefix",
            "is too long",
        ));
    }
    if parse_options > i64::from(i32::MAX) || parse_options < i64::from(i32::MIN) {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "options",
            "is too large",
        ));
    }
    let document_pointer = read_document(
        native_context,
        source_text.get_byte_slice(),
        source_kind,
        parse_options as c_int,
    )?;
    if document_pointer.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    create_document_object(
        native_context,
        &class_name,
        document_pointer,
        ns_prefix.get_byte_slice(),
        is_prefix,
    )
}

pub(crate) fn run_load_string(native_context: &mut dyn NativeContext) -> NativeResult {
    load_document(native_context, SourceKind::Memory)
}

pub(crate) fn run_load_file(native_context: &mut dyn NativeContext) -> NativeResult {
    load_document(native_context, SourceKind::File)
}

/// `simplexml_import_dom()`: an object on a DOM node, sharing its
/// document.
pub(crate) fn run_import_dom(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_name = read_class_argument(native_context, 1)?;
    let imported_node = match native_context.read_argument(0).resolve_reference() {
        PhpValue::Object(object_handle) => nphp_ext_libxml::import_object_node(&object_handle)?,
        _ => None,
    };
    let Some(mut node_pointer) = imported_node else {
        return Err(native_context.create_argument_error(
            "TypeError",
            1,
            "node",
            "must be a valid XML node",
        ));
    };
    // SAFETY: the node is live while its DOM object holds it.
    unsafe {
        let document_pointer = (*node_pointer).doc;
        if document_pointer.is_null() {
            native_context.report_warning("Imported Node must have associated Document");
            return Ok(PhpValue::Null);
        }
        if matches!(
            (*node_pointer).type_,
            libxml2_sys::XML_DOCUMENT_NODE | libxml2_sys::XML_HTML_DOCUMENT_NODE
        ) {
            node_pointer = libxml2_sys::xmlDocGetRootElement(node_pointer.cast());
        }
        if node_pointer.is_null() || (*node_pointer).type_ != libxml2_sys::XML_ELEMENT_NODE {
            native_context.report_warning("Invalid Nodetype to import");
            return Ok(PhpValue::Null);
        }
        let new_object = native_context.create_bare_object(&class_name)?;
        if let Some(sxe_object) = SxeObject::find_sxe_object(&new_object) {
            fill_document_object(
                &sxe_object,
                DocumentHolder::find_or_create_holder(document_pointer),
                node_pointer,
                b"",
                false,
            );
        }
        Ok(PhpValue::Object(new_object))
    }
}

/// php-src's `simplexml_export_node()`: the node of a SimpleXML object,
/// for `dom_import_simplexml()`.
pub(crate) fn export_element_node(
    object_handle: &ObjectHandle,
) -> Option<Result<*mut xmlNode, NativeError>> {
    let sxe_object = SxeObject::find_sxe_object(object_handle)?;
    let sxe_payload = sxe_object.read_payload();
    Some(
        sxe_payload
            .read_node()
            .map(|_| sxe_payload.find_first_node()),
    )
}

/// Puts a node of a document into a new SimpleXML object (php-src's
/// `XSLTProcessor::transformToDoc()` with a SimpleXML `$returnClass`):
/// false for an object that isn't SimpleXML's.
pub(crate) fn attach_element_node(
    object_handle: &ObjectHandle,
    node_pointer: *mut xmlNode,
) -> bool {
    let Some(sxe_object) = SxeObject::find_sxe_object(object_handle) else {
        return false;
    };
    if node_pointer.is_null() {
        return false;
    }
    // SAFETY: the caller passes a live node.
    let document_pointer = unsafe { (*node_pointer).doc };
    if document_pointer.is_null() {
        return false;
    }
    fill_document_object(
        &sxe_object,
        DocumentHolder::find_or_create_holder(document_pointer),
        node_pointer,
        b"",
        false,
    );
    true
}

/// `SimpleXMLElement::__construct()`.
pub(crate) fn run_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let parse_options = native_context.read_int_argument(1);
    let is_url = native_context.read_bool_argument(2);
    let ns_prefix = native_context.read_string_argument(3);
    let is_prefix = native_context.read_bool_argument(4);
    if source_text.get_length() > i32::MAX as usize {
        return Err(native_context.create_argument_error("Exception", 1, "data", "is too long"));
    }
    if ns_prefix.get_length() > i32::MAX as usize {
        return Err(native_context.create_argument_error(
            "Exception",
            4,
            "namespaceOrPrefix",
            "is too long",
        ));
    }
    if parse_options > i64::from(i32::MAX) || parse_options < i64::from(i32::MIN) {
        return Err(native_context.create_argument_error("Exception", 2, "options", "is invalid"));
    }
    let sxe_object = read_this_sxe(native_context)?;
    let document_pointer = read_document(
        native_context,
        source_text.get_byte_slice(),
        if is_url {
            SourceKind::File
        } else {
            SourceKind::Memory
        },
        parse_options as c_int,
    )?;
    if document_pointer.is_null() {
        return Err(NativeError::create_throw(
            "Exception",
            "String could not be parsed as XML",
        ));
    }
    // SAFETY: the new, live document.
    let root_node = unsafe { libxml2_sys::xmlDocGetRootElement(document_pointer) };
    fill_document_object(
        &sxe_object,
        DocumentHolder::create_holder(document_pointer),
        root_node,
        ns_prefix.get_byte_slice(),
        is_prefix,
    );
    Ok(PhpValue::Null)
}

/// The XPath result type's name in php-src's warning.
fn describe_xpath_type(result_type: c_int) -> &'static str {
    match result_type {
        libxml2_sys::XPATH_BOOLEAN => "bool",
        libxml2_sys::XPATH_NUMBER => "number",
        libxml2_sys::XPATH_STRING => "string",
        _ => "undefined",
    }
}

/// Frees an XPath result when it goes.
struct XPathResult {
    result_pointer: *mut libxml2_sys::xmlXPathObject,
}

impl Drop for XPathResult {
    fn drop(&mut self) {
        if !self.result_pointer.is_null() {
            // SAFETY: a result this code owns.
            unsafe { libxml2_sys::xmlXPathFreeObject(self.result_pointer) };
        }
    }
}

/// The object's XPath context, made the first time.
fn read_xpath_context(sxe_object: &SxeObject) -> *mut libxml2_sys::xmlXPathContext {
    let sxe_payload = sxe_object.read_payload();
    let mut xpath_context = sxe_payload.get_xpath_context();
    if xpath_context.is_null() {
        // SAFETY: the object's live document.
        xpath_context = unsafe { libxml2_sys::xmlXPathNewContext(sxe_payload.get_document()) };
        sxe_payload.set_xpath_context(xpath_context);
    }
    xpath_context
}

/// `SimpleXMLElement::xpath()`.
pub(crate) fn run_xpath(native_context: &mut dyn NativeContext) -> NativeResult {
    let expression_text = native_context.read_string_argument(0);
    let sxe_object = read_this_sxe(native_context)?;
    let sxe_payload = sxe_object.read_payload();
    if sxe_payload.read_iter_state().iter_type == IterType::AttributeList {
        return Ok(PhpValue::Null);
    }
    sxe_payload.read_node()?;
    let context_node = sxe_payload.find_first_node();
    if context_node.is_null() {
        return Ok(PhpValue::Null);
    }
    let xpath_context = read_xpath_context(&sxe_object);
    if xpath_context.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    let document_pointer = sxe_payload.get_document();
    let expression_c = make_c_name(expression_text.get_byte_slice());
    let result_pointer = nphp_ext_libxml::run_libxml_operation(native_context, || {
        // SAFETY: the object's live context, node and document; the
        // namespace list is freed and unset again.
        unsafe {
            libxml2_sys::nphp_xpath_set_node(xpath_context, context_node);
            let namespace_list = libxml2_sys::xmlGetNsList(document_pointer, context_node);
            let mut namespace_count = 0;
            if !namespace_list.is_null() {
                while !(*namespace_list.add(namespace_count)).is_null() {
                    namespace_count += 1;
                }
            }
            libxml2_sys::nphp_xpath_set_namespaces(
                xpath_context,
                namespace_list,
                namespace_count as c_int,
            );
            let result_pointer =
                libxml2_sys::xmlXPathEval(expression_c.as_ptr().cast(), xpath_context);
            if !namespace_list.is_null() {
                libxml2_sys::nphp_xml_free(namespace_list.cast());
                libxml2_sys::nphp_xpath_set_namespaces(xpath_context, std::ptr::null_mut(), 0);
            }
            result_pointer
        }
    });
    let xpath_result = XPathResult { result_pointer };
    if let Some(native_error) = nphp_ext_libxml::take_callback_error(native_context) {
        return Err(native_error);
    }
    if result_pointer.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: a live result.
    let result_type = unsafe { libxml2_sys::nphp_xpath_object_type(result_pointer) };
    if result_type != libxml2_sys::XPATH_NODESET {
        native_context.report_warning(&format!(
            "XPath expression must return a node set, {} returned",
            describe_xpath_type(result_type)
        ));
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: a live node-set result.
    let node_set = unsafe { libxml2_sys::nphp_xpath_object_nodeset(result_pointer) };
    if node_set.is_null() {
        return Ok(PhpValue::Array(PhpArray::create_empty()));
    }
    // SAFETY: as above.
    let node_count = unsafe { libxml2_sys::nphp_nodeset_count(node_set) };
    let mut result_items = Vec::new();
    for node_index in 0..node_count {
        // SAFETY: an item of the live set; its nodes are in the document.
        unsafe {
            let item_node = libxml2_sys::nphp_nodeset_item(node_set, node_index);
            if item_node.is_null() {
                continue;
            }
            let item_value = match (*item_node).type_ {
                libxml2_sys::XML_TEXT_NODE => create_child_value(
                    native_context,
                    &sxe_object,
                    (*item_node).parent,
                    IterType::NoIteration,
                    None,
                    None,
                    false,
                )?,
                libxml2_sys::XML_ATTRIBUTE_NODE => {
                    let attribute_namespace = (*item_node).ns;
                    let namespace_href = if attribute_namespace.is_null() {
                        None
                    } else {
                        Some(read_node_text((*attribute_namespace).href).to_vec())
                    };
                    create_child_value(
                        native_context,
                        &sxe_object,
                        (*item_node).parent,
                        IterType::AttributeList,
                        Some(read_node_text((*item_node).name)),
                        namespace_href.as_deref(),
                        false,
                    )?
                }
                libxml2_sys::XML_ELEMENT_NODE
                | libxml2_sys::XML_PI_NODE
                | libxml2_sys::XML_COMMENT_NODE => create_child_value(
                    native_context,
                    &sxe_object,
                    item_node,
                    IterType::NoIteration,
                    None,
                    None,
                    false,
                )?,
                _ => continue,
            };
            result_items.push(item_value);
        }
    }
    drop(xpath_result);
    Ok(PhpValue::Array(PhpArray::create_list(result_items)))
}

/// `SimpleXMLElement::registerXPathNamespace()`.
pub(crate) fn run_register_xpath_namespace(native_context: &mut dyn NativeContext) -> NativeResult {
    let namespace_prefix = native_context.read_string_argument(0);
    let namespace_uri = native_context.read_string_argument(1);
    let sxe_object = read_this_sxe(native_context)?;
    if sxe_object.read_payload().read_holder().is_none() {
        return Err(create_initialization_error());
    }
    let xpath_context = read_xpath_context(&sxe_object);
    let prefix_c = make_c_name(namespace_prefix.get_byte_slice());
    let uri_c = make_c_name(namespace_uri.get_byte_slice());
    // SAFETY: the object's live context.
    let register_status = unsafe {
        libxml2_sys::xmlXPathRegisterNs(
            xpath_context,
            prefix_c.as_ptr().cast(),
            uri_c.as_ptr().cast(),
        )
    };
    Ok(PhpValue::Bool(register_status == 0))
}

/// `SimpleXMLElement::asXML()` and its alias `saveXML()`.
pub(crate) fn run_as_xml(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = native_context.read_optional_string_argument(0);
    if let Some(file_name) = &file_name
        && file_name.get_byte_slice().contains(&0)
    {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "filename",
            "must not contain any null bytes",
        ));
    }
    let sxe_object = read_this_sxe(native_context)?;
    let sxe_payload = sxe_object.read_payload();
    sxe_payload.read_node()?;
    let node_pointer = sxe_payload.find_first_node();
    if node_pointer.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    let document_pointer = sxe_payload.get_document();
    // SAFETY: the object's live node and document.
    let is_root_element = unsafe {
        !(*node_pointer).parent.is_null()
            && (*(*node_pointer).parent).type_ == libxml2_sys::XML_DOCUMENT_NODE
    };
    if let Some(file_name) = file_name {
        let file_c = make_c_name(file_name.get_byte_slice());
        let written_count = nphp_ext_libxml::run_libxml_operation(native_context, || {
            // SAFETY: plain libxml2 calls on the live document.
            unsafe {
                if is_root_element {
                    i64::from(libxml2_sys::xmlSaveFormatFileEnc(
                        file_c.as_ptr(),
                        document_pointer,
                        (*document_pointer).encoding.cast(),
                        0,
                    ))
                } else {
                    let output_buffer = libxml2_sys::xmlOutputBufferCreateFilename(
                        file_c.as_ptr(),
                        std::ptr::null_mut(),
                        0,
                    );
                    if output_buffer.is_null() {
                        return -1;
                    }
                    libxml2_sys::xmlNodeDumpOutput(
                        output_buffer,
                        document_pointer,
                        node_pointer,
                        0,
                        0,
                        std::ptr::null(),
                    );
                    i64::from(libxml2_sys::xmlOutputBufferClose(output_buffer))
                }
            }
        });
        if let Some(native_error) = nphp_ext_libxml::take_callback_error(native_context) {
            return Err(native_error);
        }
        return Ok(PhpValue::Bool(written_count != -1));
    }
    let dumped_bytes = nphp_ext_libxml::run_libxml_operation(native_context, || {
        // SAFETY: the live node of the live document.
        unsafe {
            if is_root_element {
                nphp_ext_libxml::dump_document_text(document_pointer, 0)
            } else {
                nphp_ext_libxml::dump_node_text(document_pointer, node_pointer, false)
            }
        }
    });
    Ok(match dumped_bytes {
        Some(dumped_bytes) => PhpValue::String(PhpString::from(dumped_bytes)),
        None => PhpValue::Bool(false),
    })
}

/// php-src's `sxe_add_namespace_name_raw()`: the first of a prefix wins.
fn add_namespace_entry(
    namespace_table: &mut PhpArray,
    namespace_prefix: &[u8],
    namespace_href: &[u8],
) {
    let entry_key = ArrayKey::String(PhpString::from(namespace_prefix));
    if !namespace_table.contains_key(&entry_key) {
        namespace_table.set_value(entry_key, PhpValue::String(PhpString::from(namespace_href)));
    }
}

/// php-src's `sxe_add_namespace_name()`.
///
/// # Safety
/// `namespace_pointer` is a live namespace.
unsafe fn add_namespace_pointer(namespace_table: &mut PhpArray, namespace_pointer: *const xmlNs) {
    // SAFETY: as the caller promises.
    unsafe {
        add_namespace_entry(
            namespace_table,
            read_node_text((*namespace_pointer).prefix),
            read_node_text((*namespace_pointer).href),
        );
    }
}

/// `SimpleXMLElement::getNamespaces()` (php-src's `sxe_add_namespaces()`,
/// walking the tree with its own stack).
pub(crate) fn run_get_namespaces(native_context: &mut dyn NativeContext) -> NativeResult {
    let is_recursive = native_context.read_bool_argument(0);
    let sxe_object = read_this_sxe(native_context)?;
    let sxe_payload = sxe_object.read_payload();
    sxe_payload.read_node()?;
    let mut namespace_table = PhpArray::create_empty();
    let first_node = sxe_payload.find_first_node();
    // SAFETY: live nodes of the object's tree.
    unsafe {
        if !first_node.is_null() && (*first_node).type_ == libxml2_sys::XML_ELEMENT_NODE {
            let mut pending_items = vec![first_node];
            while let Some(element_node) = pending_items.pop() {
                if !(*element_node).ns.is_null() {
                    add_namespace_pointer(&mut namespace_table, (*element_node).ns);
                }
                let mut attribute_node: *mut xmlNode = (*element_node).properties.cast();
                while !attribute_node.is_null() {
                    if !(*attribute_node).ns.is_null() {
                        add_namespace_pointer(&mut namespace_table, (*attribute_node).ns);
                    }
                    attribute_node = (*attribute_node).next;
                }
                if is_recursive {
                    let mut child_items = Vec::new();
                    let mut child_node = (*element_node).children;
                    while !child_node.is_null() {
                        if (*child_node).type_ == libxml2_sys::XML_ELEMENT_NODE {
                            child_items.push(child_node);
                        }
                        child_node = (*child_node).next;
                    }
                    pending_items.extend(child_items.into_iter().rev());
                }
            }
        } else if !first_node.is_null()
            && (*first_node).type_ == libxml2_sys::XML_ATTRIBUTE_NODE
            && !(*first_node).ns.is_null()
        {
            add_namespace_pointer(&mut namespace_table, (*first_node).ns);
        }
    }
    Ok(PhpValue::Array(namespace_table))
}

/// `SimpleXMLElement::getDocNamespaces()` (php-src's
/// `sxe_add_registered_namespaces()`, with its own stack).
pub(crate) fn run_get_doc_namespaces(native_context: &mut dyn NativeContext) -> NativeResult {
    let is_recursive = native_context.read_bool_argument(0);
    let is_from_root = native_context.read_bool_argument(1);
    let sxe_object = read_this_sxe(native_context)?;
    let sxe_payload = sxe_object.read_payload();
    let start_node = if is_from_root {
        if sxe_payload.read_holder().is_none() {
            return Err(create_initialization_error());
        }
        // SAFETY: the object's live document.
        unsafe { libxml2_sys::xmlDocGetRootElement(sxe_payload.get_document()) }
    } else {
        sxe_payload.read_node()?
    };
    if start_node.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    let mut namespace_table = PhpArray::create_empty();
    let mut pending_items = vec![start_node];
    // SAFETY: live nodes of the object's tree.
    unsafe {
        while let Some(current_node) = pending_items.pop() {
            if (*current_node).type_ != libxml2_sys::XML_ELEMENT_NODE {
                continue;
            }
            let mut namespace_pointer = (*current_node).nsDef;
            while !namespace_pointer.is_null() {
                add_namespace_pointer(&mut namespace_table, namespace_pointer);
                namespace_pointer = (*namespace_pointer).next;
            }
            if is_recursive {
                let mut child_items = Vec::new();
                let mut child_node = (*current_node).children;
                while !child_node.is_null() {
                    child_items.push(child_node);
                    child_node = (*child_node).next;
                }
                pending_items.extend(child_items.into_iter().rev());
            }
        }
    }
    Ok(PhpValue::Array(namespace_table))
}

/// `children()` and `attributes()`: an object over the node's children or
/// attributes, filtered by namespace.
fn create_list_object(native_context: &mut dyn NativeContext, iter_type: IterType) -> NativeResult {
    let ns_prefix = native_context.read_optional_string_argument(0);
    let is_prefix = native_context.read_bool_argument(1);
    let sxe_object = read_this_sxe(native_context)?;
    let sxe_payload = sxe_object.read_payload();
    if iter_type == IterType::ChildElement
        && sxe_payload.read_iter_state().iter_type == IterType::AttributeList
    {
        return Ok(PhpValue::Null);
    }
    sxe_payload.read_node()?;
    let first_node = sxe_payload.find_first_node();
    if first_node.is_null() {
        return Ok(PhpValue::Null);
    }
    if sxe_payload.read_iter_state().iter_type == IterType::AttributeList {
        return Ok(PhpValue::Null);
    }
    create_child_value(
        native_context,
        &sxe_object,
        first_node,
        iter_type,
        None,
        ns_prefix.as_ref().map(PhpString::get_byte_slice),
        is_prefix,
    )
}

pub(crate) fn run_children(native_context: &mut dyn NativeContext) -> NativeResult {
    create_list_object(native_context, IterType::ChildElement)
}

pub(crate) fn run_attributes(native_context: &mut dyn NativeContext) -> NativeResult {
    create_list_object(native_context, IterType::AttributeList)
}

/// `SimpleXMLElement::getName()`.
pub(crate) fn run_get_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let sxe_object = read_this_sxe(native_context)?;
    let sxe_payload = sxe_object.read_payload();
    sxe_payload.read_node()?;
    let first_node = sxe_payload.find_first_node();
    if first_node.is_null() {
        return Ok(PhpValue::String(PhpString::create_empty()));
    }
    // SAFETY: a live node of the object's tree.
    Ok(make_text_value(unsafe { (*first_node).name }))
}

/// php-src's `xmlSplitQName2()`: the local name and prefix of a
/// qualified name, or `None` for a name without a prefix.
fn split_qualified_name(qualified_c: &std::ffi::CStr) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut prefix_pointer: *mut u8 = std::ptr::null_mut();
    // SAFETY: a NUL-terminated name; both results are copied and freed.
    unsafe {
        let local_pointer =
            libxml2_sys::xmlSplitQName2(qualified_c.as_ptr().cast(), &mut prefix_pointer);
        if local_pointer.is_null() {
            if !prefix_pointer.is_null() {
                libxml2_sys::nphp_xml_free(prefix_pointer.cast());
            }
            return None;
        }
        let local_name = libxml2_sys::take_xml_string(local_pointer).unwrap_or_default();
        let prefix_name = libxml2_sys::take_xml_string(prefix_pointer).unwrap_or_default();
        Some((local_name, prefix_name))
    }
}

/// `SimpleXMLElement::addChild()`.
pub(crate) fn run_add_child(native_context: &mut dyn NativeContext) -> NativeResult {
    let qualified_name = native_context.read_string_argument(0);
    let child_text = native_context.read_optional_string_argument(1);
    let namespace_uri = native_context.read_optional_string_argument(2);
    if qualified_name.get_length() == 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "qualifiedName",
            "must not be empty",
        ));
    }
    let sxe_object = read_this_sxe(native_context)?;
    let sxe_payload = sxe_object.read_payload();
    sxe_payload.read_node()?;
    let iter_state = sxe_payload.read_iter_state();
    if iter_state.iter_type == IterType::AttributeList {
        native_context.report_warning("Cannot add element to attributes");
        return Ok(PhpValue::Null);
    }
    let parent_node = sxe_payload.find_first_node();
    if parent_node.is_null() {
        native_context
            .report_warning("Cannot add child. Parent is not a permanent member of the XML tree");
        return Ok(PhpValue::Null);
    }
    let qualified_c = make_c_name(qualified_name.get_byte_slice());
    let split_name = split_qualified_name(&qualified_c);
    let local_name = match &split_name {
        Some((local_name, _)) => local_name.clone(),
        None => qualified_c.as_bytes().to_vec(),
    };
    let prefix_name = split_name.map(|(_, prefix_name)| prefix_name);
    let local_c = make_c_name(&local_name);
    let prefix_c = prefix_name.as_deref().map(make_c_name);
    let prefix_pointer = prefix_c
        .as_ref()
        .map_or(std::ptr::null(), |prefix_c| prefix_c.as_ptr().cast());
    let text_c = child_text
        .as_ref()
        .map(|child_text| make_c_name(child_text.get_byte_slice()));
    let new_node = nphp_ext_libxml::run_libxml_operation(native_context, || {
        // SAFETY: the object's live node; the new node is linked in.
        unsafe {
            invalidate_list_cache((*parent_node).doc);
            let new_node = libxml2_sys::xmlNewChild(
                parent_node,
                std::ptr::null_mut(),
                local_c.as_ptr().cast(),
                text_c
                    .as_ref()
                    .map_or(std::ptr::null(), |text_c| text_c.as_ptr().cast()),
            );
            if new_node.is_null() {
                return new_node;
            }
            if let Some(namespace_uri) = &namespace_uri {
                let uri_c = make_c_name(namespace_uri.get_byte_slice());
                if namespace_uri.get_length() == 0 {
                    (*new_node).ns = std::ptr::null_mut();
                    libxml2_sys::xmlNewNs(new_node, uri_c.as_ptr().cast(), prefix_pointer);
                } else {
                    let mut namespace_pointer = libxml2_sys::xmlSearchNsByHref(
                        (*parent_node).doc,
                        parent_node,
                        uri_c.as_ptr().cast(),
                    );
                    if namespace_pointer.is_null() {
                        namespace_pointer =
                            libxml2_sys::xmlNewNs(new_node, uri_c.as_ptr().cast(), prefix_pointer);
                    }
                    (*new_node).ns = namespace_pointer;
                }
            }
            new_node
        }
    });
    if let Some(native_error) = nphp_ext_libxml::take_callback_error(native_context) {
        return Err(native_error);
    }
    if new_node.is_null() {
        return Ok(PhpValue::Null);
    }
    // SAFETY: the new, live node.
    let returned_prefix = unsafe {
        if (prefix_name.is_some() || namespace_uri.is_some()) && !(*new_node).ns.is_null() {
            Some(read_node_text((*(*new_node).ns).prefix).to_vec())
        } else {
            None
        }
    };
    create_child_value(
        native_context,
        &sxe_object,
        new_node,
        IterType::NoIteration,
        Some(&local_name),
        returned_prefix.as_deref(),
        true,
    )
}

/// `SimpleXMLElement::addAttribute()`.
pub(crate) fn run_add_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let qualified_name = native_context.read_string_argument(0);
    let attribute_text = native_context.read_string_argument(1);
    let namespace_uri = native_context.read_optional_string_argument(2);
    if qualified_name.get_length() == 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "qualifiedName",
            "must not be empty",
        ));
    }
    let sxe_object = read_this_sxe(native_context)?;
    let sxe_payload = sxe_object.read_payload();
    sxe_payload.read_node()?;
    let mut element_node = sxe_payload.find_first_node();
    // SAFETY: live nodes of the object's tree.
    unsafe {
        if !element_node.is_null() && (*element_node).type_ != libxml2_sys::XML_ELEMENT_NODE {
            element_node = (*element_node).parent;
        }
    }
    if element_node.is_null() {
        native_context.report_warning("Unable to locate parent Element");
        return Ok(PhpValue::Null);
    }
    let qualified_c = make_c_name(qualified_name.get_byte_slice());
    let split_name = split_qualified_name(&qualified_c);
    let has_namespace_text = namespace_uri
        .as_ref()
        .is_some_and(|namespace_uri| namespace_uri.get_length() > 0);
    if split_name.is_none() && has_namespace_text {
        native_context.report_warning("Attribute requires prefix for namespace");
        return Ok(PhpValue::Null);
    }
    let (local_name, prefix_name) = match split_name {
        Some((local_name, prefix_name)) => (local_name, Some(prefix_name)),
        None => (qualified_c.as_bytes().to_vec(), None),
    };
    let local_c = make_c_name(&local_name);
    let prefix_c = prefix_name.as_deref().map(make_c_name);
    let uri_c = namespace_uri
        .as_ref()
        .map(|namespace_uri| make_c_name(namespace_uri.get_byte_slice()));
    let value_c = make_c_name(attribute_text.get_byte_slice());
    // SAFETY: the object's live element; the attribute is linked in.
    let is_existing = unsafe {
        let existing_attribute = libxml2_sys::xmlHasNsProp(
            element_node,
            local_c.as_ptr().cast(),
            uri_c
                .as_ref()
                .map_or(std::ptr::null(), |uri_c| uri_c.as_ptr().cast()),
        );
        !existing_attribute.is_null()
            && (*existing_attribute).type_ != libxml2_sys::XML_ATTRIBUTE_DECL
    };
    if is_existing {
        native_context.report_warning("Attribute already exists");
        return Ok(PhpValue::Null);
    }
    nphp_ext_libxml::run_libxml_operation(native_context, || {
        // SAFETY: as above.
        unsafe {
            let mut namespace_pointer: *mut xmlNs = std::ptr::null_mut();
            if let Some(uri_c) = &uri_c {
                namespace_pointer = libxml2_sys::xmlSearchNsByHref(
                    (*element_node).doc,
                    element_node,
                    uri_c.as_ptr().cast(),
                );
                if namespace_pointer.is_null() {
                    namespace_pointer = libxml2_sys::xmlNewNs(
                        element_node,
                        uri_c.as_ptr().cast(),
                        prefix_c
                            .as_ref()
                            .map_or(std::ptr::null(), |prefix_c| prefix_c.as_ptr().cast()),
                    );
                }
            }
            libxml2_sys::xmlNewNsProp(
                element_node,
                namespace_pointer,
                local_c.as_ptr().cast(),
                value_c.as_ptr().cast(),
            );
        }
    });
    Ok(PhpValue::Null)
}

/// `SimpleXMLElement::__toString()`.
pub(crate) fn run_to_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let sxe_object = read_this_sxe(native_context)?;
    let text_bytes = sxe_object
        .read_payload()
        .read_cast_text()
        .unwrap_or_default();
    Ok(PhpValue::String(PhpString::from(text_bytes)))
}

/// `SimpleXMLElement::__debugInfo()`.
pub(crate) fn run_debug_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let sxe_object = read_this_sxe(native_context)?;
    Ok(PhpValue::Array(build_property_table(
        native_context,
        &sxe_object,
        true,
    )?))
}

/// `SimpleXMLElement::count()` (php-src's
/// `php_sxe_count_elements_helper()`).
pub(crate) fn run_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let sxe_object = read_this_sxe(native_context)?;
    let sxe_payload = sxe_object.read_payload();
    let own_node = sxe_payload.read_node()?;
    let iter_state = sxe_payload.read_iter_state();
    let mut element_count = 0;
    let mut current_node = crate::sxe_object::reset_iter_node(&iter_state, own_node);
    while !current_node.is_null() {
        element_count += 1;
        // SAFETY: a live node of the object's tree.
        current_node =
            crate::sxe_object::fetch_iter_node(&iter_state, unsafe { (*current_node).next });
    }
    Ok(PhpValue::Int(element_count))
}

pub(crate) fn run_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    let sxe_object = read_this_sxe(native_context)?;
    rewind_iteration(native_context, &sxe_object)?;
    Ok(PhpValue::Null)
}

pub(crate) fn run_valid(native_context: &mut dyn NativeContext) -> NativeResult {
    let sxe_object = read_this_sxe(native_context)?;
    Ok(PhpValue::Bool(
        sxe_object.read_payload().read_iter_data().is_some(),
    ))
}

fn create_consumed_error() -> NativeError {
    NativeError::create_throw("Error", "Iterator not initialized or already consumed")
}

pub(crate) fn run_current(native_context: &mut dyn NativeContext) -> NativeResult {
    let sxe_object = read_this_sxe(native_context)?;
    match sxe_object.read_payload().read_iter_data() {
        Some(iter_data) => Ok(PhpValue::Object(iter_data)),
        None => Err(create_consumed_error()),
    }
}

pub(crate) fn run_key(native_context: &mut dyn NativeContext) -> NativeResult {
    let sxe_object = read_this_sxe(native_context)?;
    read_iteration_key(&sxe_object)
        .map(PhpValue::String)
        .ok_or_else(create_consumed_error)
}

pub(crate) fn run_next(native_context: &mut dyn NativeContext) -> NativeResult {
    let sxe_object = read_this_sxe(native_context)?;
    move_iteration_forward(native_context, &sxe_object)?;
    Ok(PhpValue::Null)
}

/// `SimpleXMLElement::hasChildren()`: whether the current value has
/// element children.
pub(crate) fn run_has_children(native_context: &mut dyn NativeContext) -> NativeResult {
    let sxe_object = read_this_sxe(native_context)?;
    let sxe_payload = sxe_object.read_payload();
    let Some(iter_data) = sxe_payload.read_iter_data() else {
        return Ok(PhpValue::Bool(false));
    };
    if sxe_payload.read_iter_state().iter_type == IterType::AttributeList {
        return Ok(PhpValue::Bool(false));
    }
    let Some(child_sxe) = SxeObject::find_sxe_object(&iter_data) else {
        return Ok(PhpValue::Bool(false));
    };
    let child_node = child_sxe.read_payload().read_node()?;
    // SAFETY: the child's live node.
    unsafe {
        let mut current_node = (*child_node).children;
        while !current_node.is_null() && (*current_node).type_ != libxml2_sys::XML_ELEMENT_NODE {
            current_node = (*current_node).next;
        }
        Ok(PhpValue::Bool(!current_node.is_null()))
    }
}

/// `SimpleXMLElement::getChildren()`: the current value.
pub(crate) fn run_get_children(native_context: &mut dyn NativeContext) -> NativeResult {
    let sxe_object = read_this_sxe(native_context)?;
    let sxe_payload = sxe_object.read_payload();
    if sxe_payload.read_iter_state().iter_type == IterType::AttributeList {
        return Ok(PhpValue::Null);
    }
    Ok(sxe_payload
        .read_iter_data()
        .map_or(PhpValue::Null, PhpValue::Object))
}
