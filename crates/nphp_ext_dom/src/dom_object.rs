//! The Rust data of DOM objects and the link between libxml2 nodes and
//! the PHP objects that wrap them (php-src's `dom_object`,
//! `php_libxml_ref_obj` and `php_libxml_node_ptr`).
//!
//! A node's `_private` field holds the id of the PHP object that wraps it
//! (0 when none does), so a node always comes back as the same object
//! while that object lives. Each wrapper holds the document it belongs to
//! ([`DocumentHolder`]); the libxml2 document is freed when the last
//! wrapper of any of its nodes goes away, as php-src's reference count on
//! the document does. A node outside the document's tree is freed with
//! its wrapper (php-src's `php_libxml_node_free_resource()`).

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;

use nphp_ext_api::nphp_runtime::php_object::find_live_object;
use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, ObjectHandle, ObjectPayload,
    PhpString, PhpValue,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlDoc, xmlNode};

use crate::node_list::ListState;
use crate::xpath::XPathState;

// php-src's dom_exception_code.
pub(crate) const INDEX_SIZE_ERR: i64 = 1;
pub(crate) const HIERARCHY_REQUEST_ERR: i64 = 3;
pub(crate) const WRONG_DOCUMENT_ERR: i64 = 4;
pub(crate) const INVALID_CHARACTER_ERR: i64 = 5;
pub(crate) const NO_MODIFICATION_ALLOWED_ERR: i64 = 7;
pub(crate) const NOT_FOUND_ERR: i64 = 8;
pub(crate) const NOT_SUPPORTED_ERR: i64 = 9;
pub(crate) const INUSE_ATTRIBUTE_ERR: i64 = 10;
pub(crate) const INVALID_STATE_ERR: i64 = 11;
pub(crate) const SYNTAX_ERR: i64 = 12;
pub(crate) const NAMESPACE_ERR: i64 = 14;

pub(crate) const XML_NAMESPACE_URI: &[u8] = b"http://www.w3.org/XML/1998/namespace";
pub(crate) const XMLNS_NAMESPACE_URI: &[u8] = b"http://www.w3.org/2000/xmlns/";

/// The settings a document's PHP objects share (php-src's
/// `libxml_doc_props`).
#[derive(Clone)]
pub(crate) struct DocumentProps {
    pub format_output: bool,
    pub validate_on_parse: bool,
    pub resolve_externals: bool,
    pub preserve_white_space: bool,
    pub substitute_entities: bool,
    pub strict_error_checking: bool,
    pub recover_errors: bool,
    /// `registerNodeClass()`: lowercase base class => class to make.
    pub class_map_items: Vec<(String, String)>,
}

impl Default for DocumentProps {
    fn default() -> Self {
        DocumentProps {
            format_output: false,
            validate_on_parse: false,
            resolve_externals: false,
            preserve_white_space: true,
            substitute_entities: false,
            strict_error_checking: true,
            recover_errors: false,
            class_map_items: Vec::new(),
        }
    }
}

/// A libxml2 document and what its PHP objects share (php-src's
/// `php_libxml_ref_obj`). The document is freed with the last holder.
pub(crate) struct DocumentHolder {
    pub document_pointer: Cell<*mut xmlDoc>,
    pub document_props: RefCell<DocumentProps>,
    /// Changes whenever the tree changes, so node lists know their
    /// cached position is stale (php-src's `cache_tag`).
    pub modification_number: Cell<u64>,
}

impl DocumentHolder {
    pub(crate) fn create_holder(document_pointer: *mut xmlDoc) -> Rc<DocumentHolder> {
        Rc::new(DocumentHolder {
            document_pointer: Cell::new(document_pointer),
            document_props: RefCell::new(DocumentProps::default()),
            modification_number: Cell::new(1),
        })
    }

    /// php-src's `php_libxml_invalidate_node_list_cache()`.
    pub(crate) fn invalidate_list_cache(&self) {
        self.modification_number
            .set(self.modification_number.get().wrapping_add(1));
    }
}

impl Drop for DocumentHolder {
    fn drop(&mut self) {
        let document_pointer = self.document_pointer.replace(std::ptr::null_mut());
        if !document_pointer.is_null() {
            // SAFETY: the document is owned by this holder, and no wrapper
            // of any of its nodes is left (each holds the holder).
            unsafe {
                (*document_pointer)._private = std::ptr::null_mut();
                libxml2_sys::xmlFreeDoc(document_pointer);
            }
        }
    }
}

/// Which of php-src's property handler tables an object uses: its
/// nearest DOM class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClassFamily {
    Node,
    NamespaceNode,
    DocumentFragment,
    Document,
    NodeList,
    NamedNodeMap,
    CharacterData,
    Attr,
    Element,
    Text,
    DocumentType,
    Notation,
    Entity,
    EntityReference,
    ProcessingInstruction,
    XPath,
    Implementation,
}

/// The Rust data of every DOM object (php-src's `dom_object` and its
/// variants).
pub(crate) struct DomPayload {
    pub class_family: ClassFamily,
    /// The wrapped node (php-src's `ptr->node`), null until set.
    pub node_pointer: Cell<*mut xmlNode>,
    /// The object id this payload put into the node's `_private`.
    pub registered_id: Cell<u32>,
    pub document_holder: RefCell<Option<Rc<DocumentHolder>>>,
    /// A `DOMNameSpaceNode`'s element (php-src's `parent_intern`), kept
    /// alive with it.
    pub parent_object: RefCell<Option<ObjectHandle>>,
    pub list_state: RefCell<Option<ListState>>,
    pub xpath_state: RefCell<Option<XPathState>>,
}

impl DomPayload {
    pub(crate) fn create_payload(class_family: ClassFamily) -> DomPayload {
        DomPayload {
            class_family,
            node_pointer: Cell::new(std::ptr::null_mut()),
            registered_id: Cell::new(0),
            document_holder: RefCell::new(None),
            parent_object: RefCell::new(None),
            list_state: RefCell::new(None),
            xpath_state: RefCell::new(None),
        }
    }

    pub(crate) fn read_holder(&self) -> Option<Rc<DocumentHolder>> {
        self.document_holder.borrow().clone()
    }

    /// The document's settings, or the defaults for a node without a
    /// document.
    pub(crate) fn read_props(&self) -> DocumentProps {
        match &*self.document_holder.borrow() {
            Some(document_holder) => document_holder.document_props.borrow().clone(),
            None => DocumentProps::default(),
        }
    }

    pub(crate) fn is_strict_error(&self) -> bool {
        match &*self.document_holder.borrow() {
            Some(document_holder) => {
                document_holder
                    .document_props
                    .borrow()
                    .strict_error_checking
            }
            None => true,
        }
    }

    pub(crate) fn invalidate_list_cache(&self) {
        if let Some(document_holder) = &*self.document_holder.borrow() {
            document_holder.invalidate_list_cache();
        }
    }

    /// Lets go of the node (php-src's `dom_objects_free_storage()`): a
    /// node outside any tree is freed, a document's holder released.
    pub(crate) fn release_node(&self) {
        let node_pointer = self.node_pointer.replace(std::ptr::null_mut());
        if node_pointer.is_null() {
            return;
        }
        // SAFETY: the node is live: its document is held by this payload,
        // and a detached node is freed only here.
        unsafe {
            if (*node_pointer)._private as usize == self.registered_id.get() as usize {
                (*node_pointer)._private = std::ptr::null_mut();
            }
            let node_type = (*node_pointer).type_;
            if node_type != libxml2_sys::XML_DOCUMENT_NODE
                && node_type != libxml2_sys::XML_HTML_DOCUMENT_NODE
            {
                nphp_ext_libxml::free_node_resource(node_pointer);
            }
        }
        self.registered_id.set(0);
    }
}

impl Drop for DomPayload {
    fn drop(&mut self) {
        self.release_node();
        // The document goes after its node, which may still use it.
        let document_holder = self.document_holder.borrow_mut().take();
        drop(document_holder);
    }
}

impl ObjectPayload for DomPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let mut owned_items = Vec::new();
        if let Some(parent_object) = self.parent_object.borrow_mut().take() {
            owned_items.push(PhpValue::Object(parent_object));
        }
        if let Some(list_state) = &mut *self.list_state.borrow_mut() {
            owned_items.extend(list_state.take_owned_values());
        }
        if let Some(xpath_state) = &mut *self.xpath_state.borrow_mut() {
            owned_items.extend(xpath_state.take_owned_values());
        }
        owned_items
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        crate::node_method::clone_object_payload(self)
    }

    fn describe_clone_error(&self) -> Option<String> {
        match self.class_family {
            ClassFamily::NodeList | ClassFamily::NamedNodeMap | ClassFamily::XPath => None,
            _ => None,
        }
    }

    fn is_uncloneable(&self) -> bool {
        matches!(
            self.class_family,
            ClassFamily::NodeList | ClassFamily::NamedNodeMap | ClassFamily::XPath
        )
    }

    fn get_property_handler(&self) -> Option<&'static (dyn std::any::Any + Send + Sync)> {
        Some(&crate::property_handler::DOM_PROPERTY_HANDLER)
    }

    fn create_iteration_payload(
        &self,
        object_handle: &ObjectHandle,
    ) -> Option<Rc<dyn ObjectPayload>> {
        crate::node_list::create_list_iteration(self, object_handle)
    }
}

/// A DOM object: its handle and its data.
#[derive(Clone)]
pub(crate) struct DomObject {
    pub object_handle: ObjectHandle,
    payload_rc: Rc<dyn ObjectPayload>,
}

impl DomObject {
    /// The DOM data of an object, if it is a DOM object.
    pub(crate) fn find_dom_object(object_handle: &ObjectHandle) -> Option<DomObject> {
        let payload_rc = object_handle.get_native_payload()?;
        payload_rc.as_any().downcast_ref::<DomPayload>()?;
        Some(DomObject {
            object_handle: object_handle.clone(),
            payload_rc,
        })
    }

    pub(crate) fn read_payload(&self) -> &DomPayload {
        self.payload_rc
            .as_any()
            .downcast_ref::<DomPayload>()
            .expect("find_dom_object keeps only DOM payloads")
    }

    pub(crate) fn get_node(&self) -> *mut xmlNode {
        self.read_payload().node_pointer.get()
    }

    pub(crate) fn read_holder(&self) -> Option<Rc<DocumentHolder>> {
        self.read_payload().read_holder()
    }

    pub(crate) fn is_strict_error(&self) -> bool {
        self.read_payload().is_strict_error()
    }

    pub(crate) fn invalidate_list_cache(&self) {
        self.read_payload().invalidate_list_cache();
    }

    pub(crate) fn get_class_name(&self) -> String {
        self.object_handle.get_display_class_name()
    }

    /// Makes the node point back at this object, as a clone's node
    /// doesn't yet.
    pub(crate) fn register_node_link(&self) {
        let node_pointer = self.get_node();
        if node_pointer.is_null() {
            return;
        }
        let object_id = self.object_handle.get_object_id();
        // SAFETY: the node is live while its object holds it.
        unsafe {
            if (*node_pointer)._private.is_null() {
                (*node_pointer)._private = object_id as usize as *mut c_void;
                self.read_payload().registered_id.set(object_id);
            }
        }
    }

    /// Points this object at `node_pointer` within `document_holder`
    /// (php-src's `php_libxml_increment_node_ptr()` and
    /// `php_libxml_increment_doc_ref()`).
    pub(crate) fn attach_node(
        &self,
        node_pointer: *mut xmlNode,
        document_holder: Option<Rc<DocumentHolder>>,
    ) {
        let dom_payload = self.read_payload();
        dom_payload.node_pointer.set(node_pointer);
        *dom_payload.document_holder.borrow_mut() = document_holder;
        self.register_node_link();
    }
}

/// php-src's `php_dom_object_get_data()`: the live object that wraps a
/// node, if any.
pub(crate) fn find_node_object(node_pointer: *mut xmlNode) -> Option<DomObject> {
    if node_pointer.is_null() {
        return None;
    }
    // SAFETY: the caller passes a live node.
    let object_id = unsafe { (*node_pointer)._private } as usize;
    if object_id == 0 || object_id > u32::MAX as usize {
        return None;
    }
    let object_handle = find_live_object(object_id as u32)?;
    let dom_object = DomObject::find_dom_object(&object_handle)?;
    (dom_object.get_node() == node_pointer).then_some(dom_object)
}

/// The class php-src's `php_dom_create_object()` makes for a node.
fn find_node_class(node_type: i32) -> Option<&'static str> {
    Some(match node_type {
        libxml2_sys::XML_DOCUMENT_NODE | libxml2_sys::XML_HTML_DOCUMENT_NODE => "DOMDocument",
        libxml2_sys::XML_DTD_NODE | libxml2_sys::XML_DOCUMENT_TYPE_NODE => "DOMDocumentType",
        libxml2_sys::XML_ELEMENT_NODE => "DOMElement",
        libxml2_sys::XML_ATTRIBUTE_NODE => "DOMAttr",
        libxml2_sys::XML_TEXT_NODE => "DOMText",
        libxml2_sys::XML_COMMENT_NODE => "DOMComment",
        libxml2_sys::XML_PI_NODE => "DOMProcessingInstruction",
        libxml2_sys::XML_ENTITY_REF_NODE => "DOMEntityReference",
        libxml2_sys::XML_ENTITY_DECL | libxml2_sys::XML_ELEMENT_DECL => "DOMEntity",
        libxml2_sys::XML_CDATA_SECTION_NODE => "DOMCdataSection",
        libxml2_sys::XML_DOCUMENT_FRAG_NODE => "DOMDocumentFragment",
        libxml2_sys::XML_NOTATION_NODE => "DOMNotation",
        libxml2_sys::XML_NAMESPACE_DECL => "DOMNameSpaceNode",
        _ => return None,
    })
}

/// php-src's `php_dom_create_object()`: the node's object, made (of the
/// class `registerNodeClass()` chose) when it has none.
pub(crate) fn create_node_value(
    native_context: &mut dyn NativeContext,
    node_pointer: *mut xmlNode,
    creator_object: Option<&DomObject>,
) -> NativeResult {
    if node_pointer.is_null() {
        return Ok(PhpValue::Null);
    }
    if let Some(dom_object) = find_node_object(node_pointer) {
        return Ok(PhpValue::Object(dom_object.object_handle));
    }
    // SAFETY: the caller passes a live node.
    let (node_type, node_document) = unsafe { ((*node_pointer).type_, (*node_pointer).doc) };
    let Some(base_class) = find_node_class(node_type) else {
        return Err(NativeError::create_throw(
            "Error",
            format!("Unsupported node type: {node_type}"),
        ));
    };
    let creator_holder = creator_object.and_then(DomObject::read_holder);
    let mut class_name = base_class.to_string();
    if let Some(creator_holder) = &creator_holder {
        let lower_base = base_class.to_ascii_lowercase();
        if let Some((_, mapped_class)) = creator_holder
            .document_props
            .borrow()
            .class_map_items
            .iter()
            .find(|(mapped_base, _)| *mapped_base == lower_base)
        {
            class_name = mapped_class.clone();
        }
    }
    let object_handle = native_context.create_bare_object(&class_name)?;
    let Some(dom_object) = DomObject::find_dom_object(&object_handle) else {
        return Ok(PhpValue::Object(object_handle));
    };
    let document_holder = if node_document.is_null() {
        None
    } else {
        match creator_holder {
            Some(creator_holder) => Some(creator_holder),
            None => Some(find_document_holder(node_document)),
        }
    };
    dom_object.attach_node(node_pointer, document_holder);
    Ok(PhpValue::Object(object_handle))
}

/// The holder of a document: its object's, or a new one.
pub(crate) fn find_document_holder(document_pointer: *mut xmlDoc) -> Rc<DocumentHolder> {
    if let Some(document_object) = find_node_object(document_pointer.cast())
        && let Some(document_holder) = document_object.read_holder()
    {
        return document_holder;
    }
    DocumentHolder::create_holder(document_pointer)
}

/// php-src's `DOM_GET_INTERN()`/`DOM_GET_OBJ()` on `$this`: the object
/// and its node; an `Error` "Couldn't fetch C" when it has none.
pub(crate) fn read_this_node(
    native_context: &mut dyn NativeContext,
) -> Result<(DomObject, *mut xmlNode), NativeError> {
    let this_object = native_context.get_this_object().ok_or_else(|| {
        NativeError::create_throw("Error", "Using $this when not in object context")
    })?;
    read_object_node(&this_object)
}

/// `DOM_GET_OBJ()` on an object.
pub(crate) fn read_object_node(
    object_handle: &ObjectHandle,
) -> Result<(DomObject, *mut xmlNode), NativeError> {
    let fetch_error = || {
        NativeError::create_throw(
            "Error",
            format!("Couldn't fetch {}", object_handle.get_display_class_name()),
        )
    };
    let dom_object = DomObject::find_dom_object(object_handle).ok_or_else(fetch_error)?;
    let node_pointer = dom_object.get_node();
    if node_pointer.is_null() {
        return Err(fetch_error());
    }
    dom_object.register_node_link();
    Ok((dom_object, node_pointer))
}

/// `$this`'s DOM data, whether or not it has a node yet.
pub(crate) fn read_this_object(
    native_context: &mut dyn NativeContext,
) -> Result<DomObject, NativeError> {
    let this_object = native_context.get_this_object().ok_or_else(|| {
        NativeError::create_throw("Error", "Using $this when not in object context")
    })?;
    DomObject::find_dom_object(&this_object).ok_or_else(|| {
        NativeError::create_throw(
            "Error",
            format!("Couldn't fetch {}", this_object.get_display_class_name()),
        )
    })
}

/// A node argument (`DOM_GET_OBJ()` on argument `parameter_index`, whose
/// type the stub already checked).
pub(crate) fn read_node_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<(DomObject, *mut xmlNode), NativeError> {
    match native_context
        .read_argument(parameter_index)
        .resolve_reference()
    {
        PhpValue::Object(object_handle) => read_object_node(&object_handle),
        _ => Err(NativeError::create_type_error("Expected a node")),
    }
}

/// A nullable node argument.
pub(crate) fn read_optional_node_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<Option<(DomObject, *mut xmlNode)>, NativeError> {
    if native_context.get_argument_count() <= parameter_index {
        return Ok(None);
    }
    match native_context
        .read_argument(parameter_index)
        .resolve_reference()
    {
        PhpValue::Object(object_handle) => read_object_node(&object_handle).map(Some),
        _ => Ok(None),
    }
}

/// The message php-src's `php_dom_throw_error()` gives a code.
pub(crate) fn describe_error_code(error_code: i64) -> &'static str {
    match error_code {
        1 => "Index Size Error",
        2 => "DOM String Size Error",
        3 => "Hierarchy Request Error",
        4 => "Wrong Document Error",
        5 => "Invalid Character Error",
        6 => "No Data Allowed Error",
        7 => "No Modification Allowed Error",
        8 => "Not Found Error",
        9 => "Not Supported Error",
        10 => "Inuse Attribute Error",
        11 => "Invalid State Error",
        12 => "Syntax Error",
        13 => "Invalid Modification Error",
        14 => "Namespace Error",
        15 => "Invalid Access Error",
        16 => "Validation Error",
        _ => "Unhandled Error",
    }
}

/// A `DOMException` with this code and message.
pub(crate) fn create_dom_exception(
    native_context: &mut dyn NativeContext,
    error_code: i64,
    error_message: &str,
) -> NativeError {
    match native_context.create_object(
        "DOMException",
        vec![
            PhpValue::String(PhpString::from(error_message)),
            PhpValue::Int(error_code),
        ],
    ) {
        Ok(exception_object) => NativeError::ThrowObject(exception_object),
        Err(native_error) => native_error,
    }
}

/// php-src's `php_dom_throw_error_with_message()`: a `DOMException`
/// when errors are strict, else a warning (or an entry of the libxml
/// error list) and `Ok`.
pub(crate) fn raise_dom_message(
    native_context: &mut dyn NativeContext,
    error_code: i64,
    error_message: &str,
    is_strict: bool,
) -> Result<(), NativeError> {
    if is_strict {
        return Err(create_dom_exception(
            native_context,
            error_code,
            error_message,
        ));
    }
    nphp_ext_libxml::issue_libxml_error(native_context, error_message);
    Ok(())
}

/// php-src's `php_dom_throw_error()`.
pub(crate) fn raise_dom_error(
    native_context: &mut dyn NativeContext,
    error_code: i64,
    is_strict: bool,
) -> Result<(), NativeError> {
    raise_dom_message(
        native_context,
        error_code,
        describe_error_code(error_code),
        is_strict,
    )
}

/// The bytes of a libxml2 string; empty for NULL.
pub(crate) fn read_text<'text>(text_pointer: *const u8) -> &'text [u8] {
    // SAFETY: every pointer passed here is NULL or a NUL-terminated
    // string of a live node or of libxml2.
    unsafe { libxml2_sys::read_xml_bytes(text_pointer) }
}

/// A PHP string of a libxml2 string (NULL gives "").
pub(crate) fn make_text_value(text_pointer: *const u8) -> PhpValue {
    PhpValue::String(PhpString::from(read_text(text_pointer)))
}

/// A PHP string, or null for a NULL libxml2 string.
pub(crate) fn make_nullable_text(text_pointer: *const u8) -> PhpValue {
    if text_pointer.is_null() {
        PhpValue::Null
    } else {
        make_text_value(text_pointer)
    }
}

/// Copies and frees a string libxml2 allocated.
pub(crate) fn take_text(text_pointer: *mut u8) -> Option<Vec<u8>> {
    // SAFETY: the caller passes a string libxml2 allocated for it.
    unsafe { libxml2_sys::take_xml_string(text_pointer) }
}

/// A NUL-terminated copy for libxml2 (cut at an inner NUL byte).
pub(crate) fn make_c_text(text_bytes: &[u8]) -> std::ffi::CString {
    nphp_ext_libxml::make_c_string(text_bytes)
}

/// The string argument `parameter_index` as bytes.
pub(crate) fn read_bytes_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Vec<u8> {
    native_context
        .read_string_argument(parameter_index)
        .get_byte_slice()
        .to_vec()
}

/// A nullable string argument.
pub(crate) fn read_optional_bytes_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Option<Vec<u8>> {
    native_context
        .read_optional_string_argument(parameter_index)
        .map(|argument_text| argument_text.get_byte_slice().to_vec())
}

/// Runs libxml2 code with the handler's context for its callbacks.
pub(crate) fn run_libxml<ResultType>(
    native_context: &mut dyn NativeContext,
    libxml_operation: impl FnOnce() -> ResultType,
) -> ResultType {
    nphp_ext_libxml::run_libxml_operation(native_context, libxml_operation)
}

/// Ends a handler that ran libxml2 code: an exception PHP code threw
/// inside a callback replaces the result.
pub(crate) fn finish_libxml_call(
    native_context: &mut dyn NativeContext,
    call_result: NativeResult,
) -> NativeResult {
    match nphp_ext_libxml::take_callback_error(native_context) {
        Some(native_error) => Err(native_error),
        None => call_result,
    }
}

/// Reports a warning with the function's name (php-src's
/// `php_error_docref(NULL, E_WARNING, ...)`).
pub(crate) fn report_dom_warning(native_context: &mut dyn NativeContext, warning_text: &str) {
    native_context.report_warning(warning_text);
}
