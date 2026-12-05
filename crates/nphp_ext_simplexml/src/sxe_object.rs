//! The Rust data of SimpleXML objects (php-src's `php_sxe_object`) and
//! the walks over libxml2 nodes they share.
//!
//! An object points at one node (pinned in `nphp_ext_libxml`, so no tree
//! change frees it while the object lives) and holds its document's
//! shared holder. What it stands for depends on its iterator state: the
//! node itself (`IterType::NoIteration`), the node's children named
//! `iter_name` (`$x->a`), all its element children (`children()`) or its
//! attributes (`attributes()`), filtered by namespace.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use nphp_ext_api::nphp_runtime::allocation_counter;
use nphp_ext_api::nphp_runtime::numeric_string::{NumericValue, parse_numeric_string};
use nphp_ext_api::nphp_runtime::php_object::{HeldValue, ScalarCastKind};
use nphp_ext_api::{
    InternalIteratorPayload, IterationCursor, NativeContext, NativeError, NativeResult,
    ObjectHandle, ObjectPayload, PhpArray, PhpString, PhpValue,
};
use nphp_ext_libxml::DocumentHolder;
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlChar, xmlDoc, xmlNode, xmlXPathContext};

/// What an object iterates (php-src's `SXE_ITER`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum IterType {
    /// The node itself.
    #[default]
    NoIteration,
    /// The node's element children named `iter_name` (`$x->a`).
    NamedElement,
    /// All the node's element children (`children()`).
    ChildElement,
    /// The node's attributes (`attributes()`).
    AttributeList,
}

/// php-src's `sxe->iter` without its current value.
#[derive(Debug, Clone, Default)]
pub(crate) struct IterState {
    pub iter_type: IterType,
    pub iter_name: Option<Vec<u8>>,
    /// The namespace (or prefix, with `is_prefix`) the nodes must have;
    /// never empty.
    pub ns_prefix: Option<Vec<u8>>,
    pub is_prefix: bool,
}

/// The Rust data of a `SimpleXMLElement`.
#[derive(Default)]
pub(crate) struct SxePayload {
    /// The node, pinned while it is set (php-src's `sxe->node`).
    node_pointer: Cell<usize>,
    document_holder: RefCell<Option<Rc<DocumentHolder>>>,
    iter_state: RefCell<IterState>,
    /// The current child while iterating (php-src's `sxe->iter.data`).
    iter_data: RefCell<Option<ObjectHandle>>,
    /// The XPath context, made by the first `xpath()` or
    /// `registerXPathNamespace()`.
    xpath_context: Cell<usize>,
    /// The last properties `get_properties` built (php-src's
    /// `sxe->properties`): the objects in it live until the next build.
    property_cache: RefCell<Option<PhpArray>>,
    /// The object of the last element `get_property_ptr_ptr` made (php-src's
    /// `sxe->tmp`), kept until the next one.
    pointer_value: RefCell<Option<PhpValue>>,
}

impl SxePayload {
    pub(crate) fn get_node(&self) -> *mut xmlNode {
        self.node_pointer.get() as *mut xmlNode
    }

    /// Points the object at a node (php-src's
    /// `php_libxml_increment_node_ptr()`): the node is pinned, the old one
    /// let go.
    pub(crate) fn set_node(&self, node_pointer: *mut xmlNode) {
        let old_node = self.get_node();
        if old_node == node_pointer {
            return;
        }
        nphp_ext_libxml::pin_node(node_pointer);
        self.node_pointer.set(node_pointer as usize);
        if !old_node.is_null() {
            // SAFETY: the old node was pinned by this object, and its
            // document is still held.
            unsafe { nphp_ext_libxml::release_node_pin(old_node) };
        }
    }

    /// php-src's `GET_NODE()`: the node, or the `Error` of an object made
    /// without one.
    pub(crate) fn read_node(&self) -> Result<*mut xmlNode, NativeError> {
        let node_pointer = self.get_node();
        if node_pointer.is_null() {
            return Err(create_initialization_error());
        }
        Ok(node_pointer)
    }

    pub(crate) fn read_holder(&self) -> Option<Rc<DocumentHolder>> {
        self.document_holder.borrow().clone()
    }

    pub(crate) fn set_holder(&self, document_holder: Option<Rc<DocumentHolder>>) {
        let old_holder = self.document_holder.replace(document_holder);
        drop(old_holder);
    }

    /// The document (php-src's `sxe->document->ptr`), or null.
    pub(crate) fn get_document(&self) -> *mut xmlDoc {
        match &*self.document_holder.borrow() {
            Some(document_holder) => document_holder.document_pointer.get(),
            None => std::ptr::null_mut(),
        }
    }

    pub(crate) fn read_iter_state(&self) -> IterState {
        self.iter_state.borrow().clone()
    }

    pub(crate) fn set_iter_state(&self, iter_state: IterState) {
        *self.iter_state.borrow_mut() = iter_state;
    }

    pub(crate) fn read_iter_data(&self) -> Option<ObjectHandle> {
        self.iter_data.borrow().clone()
    }

    pub(crate) fn set_iter_data(&self, iter_data: Option<ObjectHandle>) {
        let old_data = self.iter_data.replace(iter_data);
        drop(old_data);
    }

    /// Empties the cached properties before they are built again
    /// (php-src's `zend_hash_clean(sxe->properties)`).
    pub(crate) fn clear_property_cache(&self) {
        let old_cache = self.property_cache.borrow_mut().take();
        drop(old_cache);
    }

    /// Keeps the value `get_property_ptr_ptr` gave (php-src's `sxe->tmp`).
    pub(crate) fn set_pointer_value(&self, pointer_value: PhpValue) {
        let old_value = self.pointer_value.replace(Some(pointer_value));
        drop(old_value);
    }

    pub(crate) fn set_property_cache(&self, property_table: PhpArray) {
        let old_cache = self.property_cache.replace(Some(property_table));
        drop(old_cache);
    }

    pub(crate) fn get_xpath_context(&self) -> *mut xmlXPathContext {
        self.xpath_context.get() as *mut xmlXPathContext
    }

    pub(crate) fn set_xpath_context(&self, xpath_context: *mut xmlXPathContext) {
        self.xpath_context.set(xpath_context as usize);
    }

    /// php-src's `sxe_object_free_iterxpath()`: the object lets go of
    /// everything (its node before its document).
    pub(crate) fn release_all(&self) {
        self.set_iter_data(None);
        let old_value = self.pointer_value.borrow_mut().take();
        drop(old_value);
        *self.iter_state.borrow_mut() = IterState::default();
        let node_pointer = self.get_node();
        self.node_pointer.set(0);
        if !node_pointer.is_null() {
            // SAFETY: the node was pinned by this object; the document is
            // still held below.
            unsafe { nphp_ext_libxml::release_node_pin(node_pointer) };
        }
        let xpath_context = self.get_xpath_context();
        self.xpath_context.set(0);
        if !xpath_context.is_null() {
            // SAFETY: the context was made by this object and is freed
            // once.
            unsafe { libxml2_sys::xmlXPathFreeContext(xpath_context) };
        }
        self.set_holder(None);
    }

    /// php-src's `php_sxe_get_first_node_non_destructive()`: the node an
    /// iterating object stands for first, or the object's node.
    pub(crate) fn find_first_node(&self) -> *mut xmlNode {
        let iter_state = self.iter_state.borrow();
        if iter_state.iter_type == IterType::NoIteration {
            return self.get_node();
        }
        reset_iter_node(&iter_state, self.get_node())
    }

    /// The object as a scalar (php-src's `sxe_object_cast_ex()`).
    fn cast_scalar(&self, cast_kind: ScalarCastKind) -> PhpValue {
        if cast_kind == ScalarCastKind::Bool {
            let iter_state = self.read_iter_state();
            let first_node = if iter_state.iter_type == IterType::NoIteration {
                std::ptr::null_mut()
            } else {
                reset_iter_node(&iter_state, self.get_node())
            };
            return PhpValue::Bool(!first_node.is_null() || !self.is_empty());
        }
        let cast_text = self.read_cast_text();
        let text_value = match &cast_text {
            Some(text_bytes) => PhpValue::String(PhpString::from(text_bytes.as_slice())),
            None => PhpValue::Null,
        };
        let text_bytes = cast_text.unwrap_or_default();
        match cast_kind {
            ScalarCastKind::String => PhpValue::String(PhpString::from(text_bytes)),
            ScalarCastKind::Int => PhpValue::Int(
                nphp_ext_api::nphp_runtime::value_conversion::convert_to_int(
                    &text_value,
                    &mut Vec::new(),
                ),
            ),
            ScalarCastKind::Float => PhpValue::Float(
                nphp_ext_api::nphp_runtime::value_conversion::convert_to_float(
                    &text_value,
                    &mut Vec::new(),
                ),
            ),
            ScalarCastKind::Number | ScalarCastKind::Bool => {
                match parse_numeric_string(&text_bytes, true) {
                    Some(numeric_parse) => match numeric_parse.numeric_value {
                        NumericValue::Int(int_value) => PhpValue::Int(int_value),
                        NumericValue::Float(float_value) => PhpValue::Float(float_value),
                    },
                    None => PhpValue::Int(0),
                }
            }
        }
    }

    /// The text a cast reads (php-src's `sxe_object_cast_ex()` for the
    /// non-bool types); `None` for php-src's NULL contents.
    pub(crate) fn read_cast_text(&self) -> Option<Vec<u8>> {
        let iter_state = self.read_iter_state();
        let document_pointer = self.get_document();
        if iter_state.iter_type != IterType::NoIteration {
            let first_node = reset_iter_node(&iter_state, self.get_node());
            if first_node.is_null() {
                return None;
            }
            // SAFETY: a live node of the object's tree.
            return read_list_text(document_pointer, unsafe { (*first_node).children });
        }
        if self.get_node().is_null() && !document_pointer.is_null() {
            // SAFETY: the object's live document.
            self.set_node(unsafe { libxml2_sys::xmlDocGetRootElement(document_pointer) });
        }
        let node_pointer = self.get_node();
        if node_pointer.is_null() {
            return None;
        }
        // SAFETY: the object's live node.
        unsafe {
            if !(*node_pointer).children.is_null() {
                read_list_text(document_pointer, (*node_pointer).children)
            } else if matches!(
                (*node_pointer).type_,
                libxml2_sys::XML_COMMENT_NODE | libxml2_sys::XML_PI_NODE
            ) {
                Some(read_node_text((*node_pointer).content).to_vec())
            } else {
                None
            }
        }
    }

    /// php-src's `sxe_prop_is_empty()`.
    pub(crate) fn is_empty(&self) -> bool {
        let iter_state = self.read_iter_state();
        let own_node = self.get_node();
        if own_node.is_null() {
            return true;
        }
        let mut current_node = own_node;
        if iter_state.iter_type == IterType::NamedElement {
            current_node = reset_iter_node(&iter_state, own_node);
        }
        // SAFETY: live nodes of the object's tree.
        unsafe {
            if !current_node.is_null() && (*current_node).type_ != libxml2_sys::XML_ENTITY_DECL {
                let has_name_test = iter_state.iter_name.is_some()
                    && iter_state.iter_type == IterType::AttributeList;
                let mut attribute_node = read_attribute_list(current_node);
                while !attribute_node.is_null() {
                    if (!has_name_test
                        || is_name_equal(
                            (*attribute_node).name,
                            iter_state.iter_name.as_deref().unwrap_or_default(),
                        ))
                        && match_namespace(
                            attribute_node,
                            iter_state.ns_prefix.as_deref(),
                            iter_state.is_prefix,
                        )
                    {
                        return false;
                    }
                    attribute_node = (*attribute_node).next;
                }
            }
            let mut current_node = self.find_first_node();
            let mut uses_iterator = false;
            if current_node.is_null() || iter_state.iter_type == IterType::AttributeList {
                return true;
            }
            if (*current_node).type_ == libxml2_sys::XML_ATTRIBUTE_NODE {
                return false;
            }
            if iter_state.iter_type != IterType::ChildElement {
                let parent_node = (*current_node).parent;
                if iter_state.iter_type == IterType::NoIteration
                    || (*current_node).children.is_null()
                    || parent_node.is_null()
                    || !(*(*current_node).children).next.is_null()
                    || !(*(*current_node).children).children.is_null()
                    || (*parent_node).children == (*parent_node).last
                {
                    current_node = (*current_node).children;
                } else {
                    current_node = reset_iter_node(&iter_state, own_node);
                    uses_iterator = true;
                }
            }
            while !current_node.is_null() {
                let is_lone_node = (*current_node).children.is_null()
                    && (*current_node).prev.is_null()
                    && (*current_node).next.is_null();
                let is_skipped = if !is_lone_node {
                    (*current_node).type_ == libxml2_sys::XML_TEXT_NODE
                } else if (*current_node).type_ == libxml2_sys::XML_TEXT_NODE {
                    if !read_node_text((*current_node).content).is_empty() {
                        return false;
                    }
                    true
                } else {
                    false
                };
                if !is_skipped
                    && !((*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE
                        && !match_namespace(
                            current_node,
                            iter_state.ns_prefix.as_deref(),
                            iter_state.is_prefix,
                        ))
                    && !(*current_node).name.is_null()
                {
                    return false;
                }
                current_node = if uses_iterator {
                    fetch_iter_node(&iter_state, (*current_node).next)
                } else {
                    (*current_node).next
                };
            }
        }
        true
    }
}

impl Drop for SxePayload {
    fn drop(&mut self) {
        self.release_all();
    }
}

impl ObjectPayload for SxePayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let mut owned_items = Vec::new();
        if let Some(iter_data) = self.iter_data.borrow_mut().take() {
            owned_items.push(PhpValue::Object(iter_data));
        }
        if let Some(property_cache) = self.property_cache.borrow_mut().take() {
            owned_items.push(PhpValue::Array(property_cache));
        }
        if let Some(pointer_value) = self.pointer_value.borrow_mut().take() {
            owned_items.push(pointer_value);
        }
        owned_items
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn visit_held_values(&self, value_visitor: &mut dyn FnMut(HeldValue<'_>)) -> bool {
        if let Some(iter_data) = &*self.iter_data.borrow() {
            value_visitor(HeldValue::Object(iter_data));
        }
        if let Some(property_cache) = &*self.property_cache.borrow() {
            value_visitor(HeldValue::Array(property_cache));
        }
        if let Some(pointer_value) = &*self.pointer_value.borrow() {
            value_visitor(HeldValue::Value(pointer_value));
        }
        true
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        Some(Rc::new(self.create_clone()))
    }

    fn cast_payload_scalar(&self, cast_kind: ScalarCastKind) -> Option<PhpValue> {
        Some(self.cast_scalar(cast_kind))
    }

    fn get_property_handler(&self) -> Option<&'static (dyn std::any::Any + Send + Sync)> {
        Some(&crate::property_access::SXE_PROPERTY_HANDLER)
    }

    fn has_properties_handler(&self) -> bool {
        true
    }

    fn compare_payload(
        &self,
        other_payload: &dyn ObjectPayload,
        _diagnostic_items: &mut Vec<nphp_ext_api::RuntimeDiagnostic>,
    ) -> Option<i32> {
        // php-src's `sxe_objects_compare()`: only equality, of the same
        // node, or of the same document for objects without a node.
        let other_payload = other_payload.as_any().downcast_ref::<SxePayload>()?;
        let (own_node, other_node) = (self.get_node(), other_payload.get_node());
        Some(match (own_node.is_null(), other_node.is_null()) {
            (false, false) => i32::from(own_node != other_node),
            (true, true) => {
                let own_document = self.get_document();
                i32::from(own_document.is_null() || own_document != other_payload.get_document())
            }
            _ => 1,
        })
    }

    fn create_iteration_payload(
        &self,
        object_handle: &ObjectHandle,
    ) -> Option<Rc<dyn ObjectPayload>> {
        Some(InternalIteratorPayload::create_payload(Box::new(
            ElementCursor {
                object_handle: object_handle.clone(),
            },
        )))
    }
}

impl SxePayload {
    /// php-src's `sxe_object_clone()`: a root element copies its whole
    /// document, any other node is copied into the same document.
    fn create_clone(&self) -> SxePayload {
        let cloned_payload = SxePayload::default();
        let node_pointer = self.get_node();
        // SAFETY: the object's live node and document.
        unsafe {
            let is_root_element = !node_pointer.is_null()
                && !(*node_pointer).parent.is_null()
                && matches!(
                    (*(*node_pointer).parent).type_,
                    libxml2_sys::XML_DOCUMENT_NODE | libxml2_sys::XML_HTML_DOCUMENT_NODE
                );
            let cloned_document = if is_root_element {
                let copied_document = libxml2_sys::xmlCopyDoc(self.get_document(), 1);
                if !copied_document.is_null() {
                    cloned_payload.set_holder(Some(DocumentHolder::create_holder(copied_document)));
                }
                copied_document
            } else {
                cloned_payload.set_holder(self.read_holder());
                self.get_document()
            };
            cloned_payload.set_iter_state(self.read_iter_state());
            if !node_pointer.is_null() {
                let cloned_node = if is_root_element {
                    if cloned_document.is_null() {
                        std::ptr::null_mut()
                    } else {
                        libxml2_sys::xmlDocGetRootElement(cloned_document)
                    }
                } else {
                    libxml2_sys::xmlDocCopyNode(node_pointer, cloned_document, 1)
                };
                cloned_payload.set_node(cloned_node);
            }
        }
        cloned_payload
    }
}

/// A SimpleXML object: its handle and its data.
#[derive(Clone)]
pub(crate) struct SxeObject {
    pub object_handle: ObjectHandle,
    payload_rc: Rc<dyn ObjectPayload>,
}

impl SxeObject {
    /// The SimpleXML data of an object, if it is a `SimpleXMLElement`.
    pub(crate) fn find_sxe_object(object_handle: &ObjectHandle) -> Option<SxeObject> {
        let payload_rc = object_handle.get_native_payload()?;
        payload_rc.as_any().downcast_ref::<SxePayload>()?;
        Some(SxeObject {
            object_handle: object_handle.clone(),
            payload_rc,
        })
    }

    pub(crate) fn read_payload(&self) -> &SxePayload {
        self.payload_rc
            .as_any()
            .downcast_ref::<SxePayload>()
            .expect("find_sxe_object keeps only SimpleXML payloads")
    }
}

/// `$this` as a SimpleXML object.
pub(crate) fn read_this_sxe(
    native_context: &mut dyn NativeContext,
) -> Result<SxeObject, NativeError> {
    let this_object = native_context.get_this_object().ok_or_else(|| {
        NativeError::create_throw("Error", "Using $this when not in object context")
    })?;
    SxeObject::find_sxe_object(&this_object).ok_or_else(create_initialization_error)
}

/// The `Error` php-src's `GET_NODE()` throws.
pub(crate) fn create_initialization_error() -> NativeError {
    NativeError::create_throw("Error", "SimpleXMLElement is not properly initialized")
}

/// php-src's `node_as_zval()`: a new object of the parent's class on
/// `node_pointer`, in the parent's document.
#[allow(clippy::too_many_arguments)]
pub(crate) fn create_child_value(
    native_context: &mut dyn NativeContext,
    parent_object: &SxeObject,
    node_pointer: *mut xmlNode,
    iter_type: IterType,
    iter_name: Option<&[u8]>,
    ns_prefix: Option<&[u8]>,
    is_prefix: bool,
) -> NativeResult {
    let class_name = parent_object
        .object_handle
        .get_class_name()
        .convert_to_lossy_text();
    let child_object = native_context.create_bare_object(&class_name)?;
    // A list of many nodes stops at `memory_limit` (php-src's
    // `ZEND_HAS_OOM()` checks).
    if allocation_counter::has_pending_limit_error() {
        return Err(NativeError::create_limit_error());
    }
    let Some(child_sxe) = SxeObject::find_sxe_object(&child_object) else {
        return Ok(PhpValue::Object(child_object));
    };
    let child_payload = child_sxe.read_payload();
    child_payload.set_holder(parent_object.read_payload().read_holder());
    let ns_prefix = ns_prefix.filter(|ns_prefix| !cut_c_name(ns_prefix).is_empty());
    child_payload.set_iter_state(IterState {
        iter_type,
        iter_name: iter_name.map(<[u8]>::to_vec),
        ns_prefix: ns_prefix.map(<[u8]>::to_vec),
        is_prefix: ns_prefix.is_some() && is_prefix,
    });
    child_payload.set_node(node_pointer);
    Ok(PhpValue::Object(child_object))
}

/// A new object of `class_name` on the root element of a document it
/// takes (the end of `simplexml_load_string()` and its siblings).
pub(crate) fn fill_document_object(
    sxe_object: &SxeObject,
    document_holder: Rc<DocumentHolder>,
    node_pointer: *mut xmlNode,
    ns_prefix: &[u8],
    is_prefix: bool,
) {
    let sxe_payload = sxe_object.read_payload();
    sxe_payload.release_all();
    sxe_payload.set_iter_state(IterState {
        iter_type: IterType::NoIteration,
        iter_name: None,
        ns_prefix: (!ns_prefix.is_empty()).then(|| ns_prefix.to_vec()),
        is_prefix,
    });
    sxe_payload.set_holder(Some(document_holder));
    sxe_payload.set_node(node_pointer);
}

/// A name as libxml2 sees it: up to its first NUL byte.
pub(crate) fn cut_c_name(name_bytes: &[u8]) -> &[u8] {
    match name_bytes.iter().position(|name_byte| *name_byte == 0) {
        Some(nul_index) => &name_bytes[..nul_index],
        None => name_bytes,
    }
}

/// The bytes of a libxml2 string; empty for NULL.
pub(crate) fn read_node_text<'text>(text_pointer: *const xmlChar) -> &'text [u8] {
    // SAFETY: every pointer passed here is NULL or a NUL-terminated
    // string of a live node.
    unsafe { libxml2_sys::read_xml_bytes(text_pointer) }
}

/// `xmlStrEqual(node_name, name)`.
pub(crate) fn is_name_equal(node_name: *const xmlChar, name_bytes: &[u8]) -> bool {
    !node_name.is_null() && read_node_text(node_name) == cut_c_name(name_bytes)
}

/// php-src's `match_ns()`: whether a node is in the namespace (by URI, or
/// prefix with `is_prefix`); with none, whether it has no prefix.
///
/// # Safety
/// `node_pointer` is a live node or attribute.
pub(crate) unsafe fn match_namespace(
    node_pointer: *const xmlNode,
    ns_prefix: Option<&[u8]>,
    is_prefix: bool,
) -> bool {
    // SAFETY: as the caller promises.
    unsafe {
        let namespace_pointer = (*node_pointer).ns;
        if ns_prefix.is_none()
            && (namespace_pointer.is_null() || (*namespace_pointer).prefix.is_null())
        {
            return true;
        }
        if namespace_pointer.is_null() {
            return false;
        }
        let ns_text = if is_prefix {
            (*namespace_pointer).prefix
        } else {
            (*namespace_pointer).href
        };
        match ns_prefix {
            Some(ns_prefix) => is_name_equal(ns_text, ns_prefix),
            None => false,
        }
    }
}

/// The first attribute of an element (none for other nodes).
///
/// # Safety
/// `node_pointer` is a live node.
pub(crate) unsafe fn read_attribute_list(node_pointer: *mut xmlNode) -> *mut xmlNode {
    // SAFETY: as the caller promises; only elements have the field.
    unsafe {
        if (*node_pointer).type_ == libxml2_sys::XML_ELEMENT_NODE {
            (*node_pointer).properties.cast()
        } else {
            std::ptr::null_mut()
        }
    }
}

/// `xmlNodeListGetString(document, list, 1)`; `None` for NULL.
pub(crate) fn read_list_text(
    document_pointer: *mut xmlDoc,
    first_node: *const xmlNode,
) -> Option<Vec<u8>> {
    if first_node.is_null() {
        return None;
    }
    // SAFETY: a live list of nodes; the string is copied and freed.
    unsafe {
        let text_pointer = libxml2_sys::xmlNodeListGetString(document_pointer, first_node, 1);
        // php-src's fallible copy: past `memory_limit` the error is
        // pending and the text left out.
        if !text_pointer.is_null()
            && !allocation_counter::reserve_memory_room(
                libxml2_sys::read_xml_bytes(text_pointer).len(),
            )
        {
            libxml2_sys::nphp_xml_free(text_pointer.cast());
            return None;
        }
        libxml2_sys::take_xml_string(text_pointer)
    }
}

/// php-src's `php_sxe_iterator_fetch()` without making the current value:
/// the first node from `start_node` on that the iteration visits.
pub(crate) fn fetch_iter_node(iter_state: &IterState, start_node: *mut xmlNode) -> *mut xmlNode {
    let mut current_node = start_node;
    let ns_prefix = iter_state.ns_prefix.as_deref();
    // SAFETY: live siblings.
    unsafe {
        while !current_node.is_null() {
            let node_type = (*current_node).type_;
            let is_match = match (iter_state.iter_type, &iter_state.iter_name) {
                (IterType::AttributeList, Some(iter_name)) => {
                    node_type == libxml2_sys::XML_ATTRIBUTE_NODE
                        && is_name_equal((*current_node).name, iter_name)
                        && match_namespace(current_node, ns_prefix, iter_state.is_prefix)
                }
                (IterType::AttributeList, None) => {
                    node_type == libxml2_sys::XML_ATTRIBUTE_NODE
                        && match_namespace(current_node, ns_prefix, iter_state.is_prefix)
                }
                (IterType::NamedElement, Some(iter_name)) => {
                    node_type == libxml2_sys::XML_ELEMENT_NODE
                        && is_name_equal((*current_node).name, iter_name)
                        && match_namespace(current_node, ns_prefix, iter_state.is_prefix)
                }
                _ => {
                    node_type == libxml2_sys::XML_ELEMENT_NODE
                        && match_namespace(current_node, ns_prefix, iter_state.is_prefix)
                }
            };
            if is_match {
                break;
            }
            current_node = (*current_node).next;
        }
    }
    current_node
}

/// php-src's `php_sxe_reset_iterator_no_clear_iter_data()`: the first
/// node the iteration of the object on `own_node` visits.
pub(crate) fn reset_iter_node(iter_state: &IterState, own_node: *mut xmlNode) -> *mut xmlNode {
    if own_node.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: the object's live node.
    let start_node = unsafe {
        match iter_state.iter_type {
            IterType::AttributeList => read_attribute_list(own_node),
            _ => (*own_node).children,
        }
    };
    fetch_iter_node(iter_state, start_node)
}

/// php-src's `php_sxe_reset_iterator()`: `rewind()`.
pub(crate) fn rewind_iteration(
    native_context: &mut dyn NativeContext,
    sxe_object: &SxeObject,
) -> Result<(), NativeError> {
    let sxe_payload = sxe_object.read_payload();
    sxe_payload.set_iter_data(None);
    let own_node = sxe_payload.read_node()?;
    let iter_state = sxe_payload.read_iter_state();
    let first_node = reset_iter_node(&iter_state, own_node);
    if !first_node.is_null() {
        let iter_data = create_child_value(
            native_context,
            sxe_object,
            first_node,
            IterType::NoIteration,
            None,
            iter_state.ns_prefix.as_deref(),
            iter_state.is_prefix,
        )?;
        if let PhpValue::Object(iter_data) = iter_data {
            sxe_payload.set_iter_data(Some(iter_data));
        }
    }
    Ok(())
}

/// php-src's `php_sxe_move_forward_iterator()`: `next()`.
pub(crate) fn move_iteration_forward(
    native_context: &mut dyn NativeContext,
    sxe_object: &SxeObject,
) -> Result<(), NativeError> {
    let sxe_payload = sxe_object.read_payload();
    let Some(iter_data) = sxe_payload.read_iter_data() else {
        return Ok(());
    };
    let current_node = SxeObject::find_sxe_object(&iter_data)
        .map(|current_sxe| current_sxe.read_payload().read_node())
        .transpose()?
        .unwrap_or(std::ptr::null_mut());
    sxe_payload.set_iter_data(None);
    if current_node.is_null() {
        return Ok(());
    }
    let iter_state = sxe_payload.read_iter_state();
    // SAFETY: the node is pinned by the current value until just now, and
    // still by the tree or the document.
    let next_node = fetch_iter_node(&iter_state, unsafe { (*current_node).next });
    if !next_node.is_null() {
        let iter_data = create_child_value(
            native_context,
            sxe_object,
            next_node,
            IterType::NoIteration,
            None,
            iter_state.ns_prefix.as_deref(),
            iter_state.is_prefix,
        )?;
        if let PhpValue::Object(iter_data) = iter_data {
            sxe_payload.set_iter_data(Some(iter_data));
        }
    }
    Ok(())
}

/// The name of the current value's node (`key()`), or `None`.
pub(crate) fn read_iteration_key(sxe_object: &SxeObject) -> Option<PhpString> {
    let iter_data = sxe_object.read_payload().read_iter_data()?;
    let current_sxe = SxeObject::find_sxe_object(&iter_data)?;
    let current_node = current_sxe.read_payload().get_node();
    if current_node.is_null() {
        return None;
    }
    // SAFETY: the node is pinned by the current value.
    Some(PhpString::from(read_node_text(unsafe {
        (*current_node).name
    })))
}

/// `foreach` over a SimpleXML object, on the object's own iterator state
/// (php-src's `php_sxe_iterator_funcs`).
struct ElementCursor {
    object_handle: ObjectHandle,
}

impl ElementCursor {
    fn read_sxe_object(&self) -> Result<SxeObject, NativeError> {
        SxeObject::find_sxe_object(&self.object_handle).ok_or_else(create_initialization_error)
    }
}

impl IterationCursor for ElementCursor {
    fn rewind_cursor(&mut self, native_context: &mut dyn NativeContext) -> Result<(), NativeError> {
        let sxe_object = self.read_sxe_object()?;
        rewind_iteration(native_context, &sxe_object)
    }

    fn is_cursor_valid(
        &mut self,
        _native_context: &mut dyn NativeContext,
    ) -> Result<bool, NativeError> {
        Ok(self
            .read_sxe_object()?
            .read_payload()
            .read_iter_data()
            .is_some())
    }

    fn read_cursor_value(&mut self, _native_context: &mut dyn NativeContext) -> NativeResult {
        Ok(self
            .read_sxe_object()?
            .read_payload()
            .read_iter_data()
            .map_or(PhpValue::Null, PhpValue::Object))
    }

    fn read_cursor_key(&mut self, _native_context: &mut dyn NativeContext) -> NativeResult {
        Ok(read_iteration_key(&self.read_sxe_object()?).map_or(PhpValue::Null, PhpValue::String))
    }

    fn move_cursor_forward(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        let sxe_object = self.read_sxe_object()?;
        move_iteration_forward(native_context, &sxe_object)
    }
}

/// php-src's `php_libxml_invalidate_node_list_cache_from_doc()`.
pub(crate) fn invalidate_list_cache(document_pointer: *mut xmlDoc) {
    if let Some(document_holder) = DocumentHolder::find_holder(document_pointer) {
        document_holder.invalidate_list_cache();
    }
}

/// A copy of a libxml2 string as a PHP string.
pub(crate) fn make_text_value(text_pointer: *const xmlChar) -> PhpValue {
    PhpValue::String(PhpString::from(read_node_text(text_pointer)))
}
