//! What the XML extensions share about the libxml2 trees PHP objects
//! wrap, ported from php-src's `php_libxml_ref_obj`,
//! `php_libxml_node_ptr`, `php_libxml_register_export()` and
//! `php_libxml_import_node()`.
//!
//! - A document has one [`DocumentHolder`] whichever extension wraps it
//!   first (dom, simplexml): each PHP object of its nodes holds it, and
//!   the document is freed with the last one. The holder of a document is
//!   found again from the document ([`DocumentHolder::find_holder`]), so
//!   `simplexml_import_dom()` and `dom_import_simplexml()` share it.
//! - A node a PHP object refers to is never freed under it: DOM marks the
//!   node with its object's id in `_private`, SimpleXML pins it
//!   ([`pin_node`]); [`is_node_held`] is php-src's `node->_private !=
//!   NULL` test, which the freeing code asks.
//! - [`register_node_export`] and [`import_object_node`] give the node of
//!   another extension's object (php-src's export table).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{c_int, c_void};
use std::rc::{Rc, Weak};

use nphp_ext_api::{NativeContext, NativeError, NativeResult, ObjectHandle};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlDoc, xmlNode};

/// The settings a document's PHP objects share (php-src's
/// `libxml_doc_props`).
#[derive(Clone)]
pub struct DocumentProps {
    pub format_output: bool,
    pub validate_on_parse: bool,
    pub resolve_externals: bool,
    pub preserve_white_space: bool,
    pub substitute_entities: bool,
    pub strict_error_checking: bool,
    pub recover_errors: bool,
    /// DOM's `registerNodeClass()`: lowercase base class => class to make.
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
pub struct DocumentHolder {
    pub document_pointer: Cell<*mut xmlDoc>,
    pub document_props: RefCell<DocumentProps>,
    /// Changes whenever the tree changes, so node lists know their
    /// cached position is stale (php-src's `cache_tag`).
    pub modification_number: Cell<u64>,
}

thread_local! {
    /// The live holder of each document, by the document's address.
    static HOLDER_MAP: RefCell<HashMap<usize, Weak<DocumentHolder>>> =
        RefCell::new(HashMap::new());
    /// How many SimpleXML objects refer to each node, by its address.
    static NODE_PIN_MAP: RefCell<HashMap<usize, usize>> = RefCell::new(HashMap::new());
    /// The functions that give the node of an extension's object.
    static NODE_EXPORT_ITEMS: RefCell<Vec<NodeExporter>> = const { RefCell::new(Vec::new()) };
    /// The dom extension's function that gives a node's PHP object.
    static NODE_WRAPPER_ITEM: Cell<Option<NodeWrapper>> = const { Cell::new(None) };
    /// The functions that put a node into a new object of an extension.
    static NODE_ATTACHER_ITEMS: RefCell<Vec<NodeAttacher>> = const { RefCell::new(Vec::new()) };
    /// Documents whose last holder went while a pinned node still pointed
    /// into them (DOM moved the node there: `adoptNode()`); freed with
    /// the last such pin, or taken over by a new holder.
    static RETAINED_DOCUMENT_ITEMS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

/// Whether a pinned node still belongs to the document (in its tree or
/// detached from it), so freeing the document would leave it dangling.
fn has_pinned_node_in(document_pointer: *mut xmlDoc) -> bool {
    NODE_PIN_MAP.with(|pin_map| {
        pin_map.borrow().keys().any(|node_address| {
            let node_pointer = *node_address as *const xmlNode;
            // SAFETY: a pinned node is never freed, nor is its document
            // while the pin lasts (this function keeps it).
            unsafe { (*node_pointer).doc == document_pointer }
        })
    })
}

impl DocumentHolder {
    /// The holder of a new document, which it owns from now on.
    pub fn create_holder(document_pointer: *mut xmlDoc) -> Rc<DocumentHolder> {
        let document_holder = Rc::new(DocumentHolder {
            document_pointer: Cell::new(document_pointer),
            document_props: RefCell::new(DocumentProps::default()),
            modification_number: Cell::new(1),
        });
        if !document_pointer.is_null() {
            // A retained document has an owner again.
            RETAINED_DOCUMENT_ITEMS.with(|retained_items| {
                retained_items
                    .borrow_mut()
                    .retain(|retained_address| *retained_address != document_pointer as usize);
            });
            HOLDER_MAP.with(|holder_map| {
                holder_map
                    .borrow_mut()
                    .insert(document_pointer as usize, Rc::downgrade(&document_holder));
            });
        }
        document_holder
    }

    /// The live holder of a document, if a PHP object holds it.
    pub fn find_holder(document_pointer: *mut xmlDoc) -> Option<Rc<DocumentHolder>> {
        if document_pointer.is_null() {
            return None;
        }
        HOLDER_MAP.with(|holder_map| {
            holder_map
                .borrow()
                .get(&(document_pointer as usize))
                .and_then(Weak::upgrade)
        })
    }

    /// The document's holder, made when no PHP object holds it yet.
    pub fn find_or_create_holder(document_pointer: *mut xmlDoc) -> Rc<DocumentHolder> {
        Self::find_holder(document_pointer).unwrap_or_else(|| Self::create_holder(document_pointer))
    }

    /// php-src's `php_libxml_invalidate_node_list_cache()`.
    pub fn invalidate_list_cache(&self) {
        self.modification_number
            .set(self.modification_number.get().wrapping_add(1));
    }
}

impl Drop for DocumentHolder {
    fn drop(&mut self) {
        let document_pointer = self.document_pointer.replace(std::ptr::null_mut());
        if document_pointer.is_null() {
            return;
        }
        HOLDER_MAP.with(|holder_map| {
            let mut holder_map = holder_map.borrow_mut();
            if holder_map
                .get(&(document_pointer as usize))
                .is_some_and(|weak_holder| weak_holder.strong_count() == 0)
            {
                holder_map.remove(&(document_pointer as usize));
            }
        });
        // SAFETY: the document is owned by this holder, and no PHP object
        // of any of its nodes is left (each holds the holder), except a
        // SimpleXML object on a node DOM moved here: then the document is
        // kept until that node goes.
        unsafe {
            (*document_pointer)._private = std::ptr::null_mut();
            if has_pinned_node_in(document_pointer) {
                RETAINED_DOCUMENT_ITEMS.with(|retained_items| {
                    retained_items.borrow_mut().push(document_pointer as usize);
                });
                return;
            }
            libxml2_sys::xmlFreeDoc(document_pointer);
        }
    }
}

/// Keeps a node from being freed while a SimpleXML object refers to it
/// (php-src's `php_libxml_increment_node_ptr()`).
pub fn pin_node(node_pointer: *mut xmlNode) {
    if node_pointer.is_null() {
        return;
    }
    NODE_PIN_MAP.with(|pin_map| {
        *pin_map
            .borrow_mut()
            .entry(node_pointer as usize)
            .or_insert(0) += 1;
    });
}

/// Lets go of a node [`pin_node`] kept (php-src's
/// `php_libxml_node_decrement_resource()`): a node no PHP object holds
/// any more is freed when no tree holds it either.
///
/// # Safety
/// `node_pointer` is a live node this code pinned, and its document is
/// still alive.
pub unsafe fn release_node_pin(node_pointer: *mut xmlNode) {
    if node_pointer.is_null() {
        return;
    }
    let is_released = NODE_PIN_MAP.with(|pin_map| {
        let mut pin_map = pin_map.borrow_mut();
        match pin_map.get_mut(&(node_pointer as usize)) {
            Some(pin_count) if *pin_count > 1 => {
                *pin_count -= 1;
                false
            }
            Some(_) => {
                pin_map.remove(&(node_pointer as usize));
                true
            }
            None => false,
        }
    });
    if is_released {
        // SAFETY: as the caller promises; the node is freed only when
        // nothing holds it.
        let document_pointer = unsafe { (*node_pointer).doc };
        unsafe { crate::free_node_resource(node_pointer) };
        free_retained_document(document_pointer);
    }
}

/// Frees a retained document once no pinned node points into it.
fn free_retained_document(document_pointer: *mut xmlDoc) {
    let is_retained = RETAINED_DOCUMENT_ITEMS.with(|retained_items| {
        retained_items
            .borrow()
            .contains(&(document_pointer as usize))
    });
    if !is_retained || has_pinned_node_in(document_pointer) {
        return;
    }
    RETAINED_DOCUMENT_ITEMS.with(|retained_items| {
        retained_items
            .borrow_mut()
            .retain(|retained_address| *retained_address != document_pointer as usize);
    });
    // SAFETY: a document no holder owns and no PHP object refers to.
    unsafe { libxml2_sys::xmlFreeDoc(document_pointer) };
}

/// Whether a SimpleXML object refers to the node.
pub fn is_node_pinned(node_pointer: *const xmlNode) -> bool {
    NODE_PIN_MAP.with(|pin_map| {
        let pin_map = pin_map.borrow();
        !pin_map.is_empty() && pin_map.contains_key(&(node_pointer as usize))
    })
}

/// Whether a PHP object holds the node, so freeing a tree must leave it
/// alone (php-src's `node->_private != NULL`).
///
/// # Safety
/// `node_pointer` is a live node.
pub unsafe fn is_node_held(node_pointer: *const xmlNode) -> bool {
    // SAFETY: as the caller promises.
    !unsafe { (*node_pointer)._private }.is_null() || is_node_pinned(node_pointer)
}

/// Gives the libxml2 node of an extension's object (null when it has
/// none, or the error the extension throws then), or `None` when the
/// object isn't one of the extension's (php-src's
/// `php_libxml_export_node`).
pub type NodeExporter = fn(&ObjectHandle) -> Option<Result<*mut xmlNode, NativeError>>;

/// Adds an extension's [`NodeExporter`] (php-src's
/// `php_libxml_register_export()`), once.
pub fn register_node_export(node_exporter: NodeExporter) {
    NODE_EXPORT_ITEMS.with(|export_items| {
        let mut export_items = export_items.borrow_mut();
        if !export_items
            .iter()
            .any(|registered_exporter| *registered_exporter as usize == node_exporter as usize)
        {
            export_items.push(node_exporter);
        }
    });
}

/// The libxml2 node of a DOM or SimpleXML object (php-src's
/// `php_libxml_import_node()`): `Ok(None)` for any other object, or one
/// without a node; the error an extension throws for one of its objects
/// that isn't set up.
pub fn import_object_node(
    object_handle: &ObjectHandle,
) -> Result<Option<*mut xmlNode>, NativeError> {
    let export_items = NODE_EXPORT_ITEMS.with(|export_items| export_items.borrow().clone());
    match export_items
        .iter()
        .find_map(|node_exporter| node_exporter(object_handle))
    {
        Some(Ok(node_pointer)) => Ok((!node_pointer.is_null()).then_some(node_pointer)),
        Some(Err(native_error)) => Err(native_error),
        None => Ok(None),
    }
}

/// Gives the PHP object of a libxml2 node (php-src's
/// `php_dom_create_object()`), making it when the node has none: a
/// `DOMDocument`, `DOMElement`, ... or, for a node of a document made by
/// the modern API, a `Dom\XMLDocument`, `Dom\Element`, ...
pub type NodeWrapper = fn(&mut dyn NativeContext, *mut xmlNode) -> NativeResult;

/// Sets the dom extension's [`NodeWrapper`], which other extensions
/// (xsl) use to hand nodes to PHP code.
pub fn register_node_wrapper(node_wrapper: NodeWrapper) {
    NODE_WRAPPER_ITEM.with(|wrapper_item| wrapper_item.set(Some(node_wrapper)));
}

/// The PHP object of a libxml2 node through the dom extension's
/// [`NodeWrapper`]; `None` when no wrapper is registered.
pub fn wrap_libxml_node(
    native_context: &mut dyn NativeContext,
    node_pointer: *mut xmlNode,
) -> Option<NativeResult> {
    let node_wrapper = NODE_WRAPPER_ITEM.with(Cell::get)?;
    Some(node_wrapper(native_context, node_pointer))
}

/// Makes a new object of one of the extension's classes, still without a
/// node (made with `NativeContext::create_bare_object()`), hold a node:
/// true when the object was the extension's and now holds the node and
/// its document (php-src's `php_libxml_increment_doc_ref()` and
/// `php_libxml_increment_node_ptr()` on a new object, as
/// `XSLTProcessor::transformToDoc()` does for its `$returnClass`).
pub type NodeAttacher = fn(&ObjectHandle, *mut xmlNode) -> bool;

/// Adds an extension's [`NodeAttacher`], once.
pub fn register_node_attacher(node_attacher: NodeAttacher) {
    NODE_ATTACHER_ITEMS.with(|attacher_items| {
        let mut attacher_items = attacher_items.borrow_mut();
        if !attacher_items
            .iter()
            .any(|registered_attacher| *registered_attacher as usize == node_attacher as usize)
        {
            attacher_items.push(node_attacher);
        }
    });
}

/// Puts a node (and its document) into a new object of the dom or
/// SimpleXML extension through their [`NodeAttacher`]s: false when no
/// extension took the object.
pub fn attach_object_node(object_handle: &ObjectHandle, node_pointer: *mut xmlNode) -> bool {
    let attacher_items = NODE_ATTACHER_ITEMS.with(|attacher_items| attacher_items.borrow().clone());
    attacher_items
        .iter()
        .any(|node_attacher| node_attacher(object_handle, node_pointer))
}

/// php-src's `php_libxml_write_smart_str()`: an output callback whose
/// context is a `Vec<u8>`.
///
/// # Safety
/// `output_buffer` is a live `Vec<u8>`, `written_bytes` has
/// `written_length` readable bytes.
pub unsafe extern "C" fn append_output_bytes(
    output_buffer: *mut c_void,
    written_bytes: *const std::ffi::c_char,
    written_length: c_int,
) -> c_int {
    // SAFETY: the context is the `Vec<u8>` the caller passed, and libxml2
    // hands over `written_length` readable bytes.
    unsafe {
        let output_buffer = &mut *output_buffer.cast::<Vec<u8>>();
        output_buffer.extend_from_slice(std::slice::from_raw_parts(
            written_bytes.cast::<u8>(),
            written_length.max(0) as usize,
        ));
    }
    written_length
}

/// php-src's `php_libxml_default_dump_doc_to_str()`, with the
/// document's own encoding.
///
/// # Safety
/// `document_pointer` is a live document.
pub unsafe fn dump_document_text(
    document_pointer: *mut xmlDoc,
    save_options: c_int,
) -> Option<Vec<u8>> {
    let mut output_bytes: Vec<u8> = Vec::new();
    // SAFETY: plain libxml2 calls; the buffer outlives the save context.
    unsafe {
        let save_context = libxml2_sys::xmlSaveToIO(
            Some(append_output_bytes),
            None,
            (&mut output_bytes as *mut Vec<u8>).cast(),
            (*document_pointer).encoding.cast(),
            save_options,
        );
        if save_context.is_null() {
            return None;
        }
        let mut save_status = libxml2_sys::xmlSaveDoc(save_context, document_pointer);
        save_status |= libxml2_sys::xmlSaveClose(save_context) as std::ffi::c_long;
        if save_status < 0 {
            return None;
        }
    }
    Some(output_bytes)
}

/// php-src's `php_libxml_default_dump_node_to_str()`, with the
/// document's own encoding.
///
/// # Safety
/// `document_pointer` and `node_pointer` are live, the node in the
/// document.
pub unsafe fn dump_node_text(
    document_pointer: *mut xmlDoc,
    node_pointer: *mut xmlNode,
    is_formatted: bool,
) -> Option<Vec<u8>> {
    let mut output_bytes: Vec<u8> = Vec::new();
    // SAFETY: plain libxml2 calls; the buffer outlives the output buffer.
    unsafe {
        let output_buffer = libxml2_sys::xmlOutputBufferCreateIO(
            Some(append_output_bytes),
            None,
            (&mut output_bytes as *mut Vec<u8>).cast(),
            std::ptr::null_mut(),
        );
        if output_buffer.is_null() {
            return None;
        }
        libxml2_sys::xmlNodeDumpOutput(
            output_buffer,
            document_pointer,
            node_pointer,
            0,
            is_formatted as c_int,
            (*document_pointer).encoding.cast(),
        );
        if libxml2_sys::xmlOutputBufferFlush(output_buffer) < 0 {
            libxml2_sys::xmlOutputBufferClose(output_buffer);
            return None;
        }
        libxml2_sys::xmlOutputBufferClose(output_buffer);
    }
    Some(output_bytes)
}
