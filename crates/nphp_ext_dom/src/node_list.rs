//! `DOMNodeList` and `DOMNamedNodeMap`, ported from php-src's
//! `obj_map.c`, `nodelist.c`, `namednodemap.c` and `dom_iterators.c`.
//!
//! A list is live: it keeps its base object and walks the tree each
//! time, remembering the last item it found (as php-src does) so a
//! forward walk doesn't start over while the document hasn't changed.

use std::rc::Rc;

use nphp_ext_api::{
    InternalIteratorPayload, IterationCursor, NativeContext, NativeContextShortcut, NativeError,
    NativeResult, ObjectHandle, ObjectPayload, PhpString, PhpValue, create_internal_iterator,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlDtd, xmlNode};

use crate::dom_object::{
    ClassFamily, DomObject, DomPayload, create_node_value, make_c_text, read_text, read_this_object,
};
use crate::property_handler::sync_entity_declaration;
use crate::tree_edit::find_next_in_tree;

/// What a list holds (php-src's obj_map handlers).
#[derive(Clone)]
pub(crate) enum ListKind {
    ChildNodes,
    Attributes,
    /// `getElementsByTagName()`/`getElementsByTagNameNS()`: elements below
    /// the base whose local name (or `*`) and namespace (`None`: any)
    /// match.
    TagName {
        namespace_bytes: Option<Vec<u8>>,
        local_bytes: Vec<u8>,
    },
    Entities,
    Notations,
    /// An XPath result.
    NodeSet(Vec<PhpValue>),
}

impl ListKind {
    fn is_named_map(&self) -> bool {
        matches!(
            self,
            ListKind::Attributes | ListKind::Entities | ListKind::Notations
        )
    }

    /// php-src's `use_cache`.
    fn uses_cache(&self) -> bool {
        matches!(self, ListKind::ChildNodes | ListKind::TagName { .. })
    }
}

/// php-src's `dom_nnodemap_object`.
pub(crate) struct ListState {
    pub base_object: Option<ObjectHandle>,
    pub list_kind: ListKind,
    cached_length: i64,
    cache_number: u64,
    cached_item: Option<(ObjectHandle, i64)>,
}

impl ListState {
    pub(crate) fn take_owned_values(&mut self) -> Vec<PhpValue> {
        let mut owned_items = Vec::new();
        if let Some(base_object) = self.base_object.take() {
            owned_items.push(PhpValue::Object(base_object));
        }
        if let Some((cached_object, _)) = self.cached_item.take() {
            owned_items.push(PhpValue::Object(cached_object));
        }
        if let ListKind::NodeSet(node_items) = &mut self.list_kind {
            owned_items.append(node_items);
        }
        owned_items
    }
}

/// php-src's `php_dom_create_obj_map()`: a new `DOMNodeList` or
/// `DOMNamedNodeMap` over `base_object`.
pub(crate) fn create_list_object(
    native_context: &mut dyn NativeContext,
    base_object: &DomObject,
    list_kind: ListKind,
) -> NativeResult {
    let class_name = if list_kind.is_named_map() {
        "DOMNamedNodeMap"
    } else {
        "DOMNodeList"
    };
    let list_object = native_context.create_bare_object(class_name)?;
    if let Some(list_dom) = DomObject::find_dom_object(&list_object) {
        *list_dom.read_payload().list_state.borrow_mut() = Some(ListState {
            base_object: Some(base_object.object_handle.clone()),
            list_kind,
            cached_length: -1,
            cache_number: 0,
            cached_item: None,
        });
    }
    Ok(PhpValue::Object(list_object))
}

/// The base node of a list, if its object still has one.
fn read_base_node(list_state: &ListState) -> (*mut xmlNode, Option<DomObject>) {
    let Some(base_object) = list_state
        .base_object
        .as_ref()
        .and_then(DomObject::find_dom_object)
    else {
        return (std::ptr::null_mut(), None);
    };
    (base_object.get_node(), Some(base_object))
}

fn read_modification_number(base_object: &Option<DomObject>) -> u64 {
    base_object
        .as_ref()
        .and_then(DomObject::read_holder)
        .map_or(0, |document_holder| {
            document_holder.modification_number.get()
        })
}

/// php-src's `dom_nodelist_iter_start_first_child()`.
fn find_first_child(node_pointer: *mut xmlNode) -> *mut xmlNode {
    // SAFETY: a live node.
    unsafe {
        if (*node_pointer).type_ == libxml2_sys::XML_ENTITY_REF_NODE {
            sync_entity_declaration(node_pointer);
        }
        (*node_pointer).children
    }
}

/// php-src's `php_dom_first_child_of_container_node()`.
fn find_container_first_child(node_pointer: *mut xmlNode) -> *mut xmlNode {
    // SAFETY: a live node.
    unsafe {
        let node_type = (*node_pointer).type_;
        if node_type == libxml2_sys::XML_DOCUMENT_NODE
            || node_type == libxml2_sys::XML_HTML_DOCUMENT_NODE
        {
            libxml2_sys::xmlDocGetRootElement(node_pointer.cast())
        } else {
            (*node_pointer).children
        }
    }
}

/// php-src's `dom_get_elements_by_tag_name_ns_raw()`: the element at
/// `wanted_index` from `start_node` on (counting in `found_count`).
pub(crate) fn find_element_by_tag_name(
    base_node: *mut xmlNode,
    start_node: *mut xmlNode,
    namespace_bytes: Option<&[u8]>,
    local_bytes: &[u8],
    found_count: &mut i64,
    wanted_index: i64,
) -> *mut xmlNode {
    let mut current_node = start_node;
    if current_node.is_null() {
        return std::ptr::null_mut();
    }
    let is_any_local = local_bytes == b"*";
    let is_any_namespace = namespace_bytes.is_none_or(|namespace_bytes| namespace_bytes == b"*");
    while *found_count <= wanted_index {
        // SAFETY: walking a live tree.
        unsafe {
            if (*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE
                && (is_any_local || read_text((*current_node).name) == local_bytes)
            {
                let node_namespace = (*current_node).ns;
                let is_namespace_match = is_any_namespace
                    || (namespace_bytes == Some(b"".as_slice()) && node_namespace.is_null())
                    || (!node_namespace.is_null()
                        && Some(read_text((*node_namespace).href)) == namespace_bytes);
                if is_namespace_match {
                    if *found_count == wanted_index {
                        return current_node;
                    }
                    *found_count += 1;
                }
            }
        }
        current_node = find_next_in_tree(current_node, base_node);
        if current_node.is_null() {
            return std::ptr::null_mut();
        }
    }
    std::ptr::null_mut()
}

/// php-src's `php_dom_libxml_hash_iter()`: the `item_index`-th entry of
/// a libxml2 hash table in its scan order.
fn find_hash_entry(hash_table: *mut std::ffi::c_void, item_index: i64) -> *mut xmlNode {
    struct HashSearch {
        current_index: i64,
        wanted_index: i64,
        found_node: *mut xmlNode,
    }
    unsafe extern "C" fn scan_hash_entry(
        entry_payload: *mut std::ffi::c_void,
        search_data: *mut std::ffi::c_void,
        _entry_name: *const u8,
    ) {
        // SAFETY: the data is the search below.
        let hash_search = unsafe { &mut *search_data.cast::<HashSearch>() };
        if hash_search.current_index < hash_search.wanted_index {
            hash_search.current_index += 1;
        } else if hash_search.found_node.is_null() {
            hash_search.found_node = entry_payload.cast();
        }
    }
    if hash_table.is_null() || item_index < 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: a live hash table of a DTD.
    unsafe {
        let hash_size = libxml2_sys::xmlHashSize(hash_table) as i64;
        if hash_size <= 0 || item_index >= hash_size {
            return std::ptr::null_mut();
        }
        let mut hash_search = HashSearch {
            current_index: 0,
            wanted_index: item_index,
            found_node: std::ptr::null_mut(),
        };
        libxml2_sys::xmlHashScan(
            hash_table,
            Some(scan_hash_entry),
            (&mut hash_search as *mut HashSearch).cast(),
        );
        hash_search.found_node
    }
}

/// php-src's `create_notation()`: DOM's notation node, an entity in
/// disguise.
pub(crate) fn create_notation_node(
    notation_pointer: *mut libxml2_sys::xmlNotation,
) -> *mut xmlNode {
    // SAFETY: a live notation; the new node is DOM's own.
    unsafe {
        let entity_pointer =
            libxml2_sys::nphp_xml_malloc(std::mem::size_of::<libxml2_sys::xmlEntity>())
                .cast::<libxml2_sys::xmlEntity>();
        if entity_pointer.is_null() {
            return std::ptr::null_mut();
        }
        std::ptr::write_bytes(entity_pointer, 0, 1);
        (*entity_pointer).type_ = libxml2_sys::XML_NOTATION_NODE;
        (*entity_pointer).name = libxml2_sys::xmlStrdup((*notation_pointer).name);
        (*entity_pointer).ExternalID = libxml2_sys::xmlStrdup((*notation_pointer).PublicID);
        (*entity_pointer).SystemID = libxml2_sys::xmlStrdup((*notation_pointer).SystemID);
        entity_pointer.cast()
    }
}

fn read_dtd_table(base_node: *mut xmlNode, is_entities: bool) -> *mut std::ffi::c_void {
    if base_node.is_null() {
        return std::ptr::null_mut();
    }
    let dtd_pointer = base_node.cast::<xmlDtd>();
    // SAFETY: the base of an entities/notations map is a live DTD.
    unsafe {
        if is_entities {
            (*dtd_pointer).entities
        } else {
            (*dtd_pointer).notations
        }
    }
}

/// php-src's `php_dom_get_nodelist_length()` / the handlers' `length`.
fn compute_list_length(list_state: &mut ListState) -> i64 {
    let (base_node, base_object) = read_base_node(list_state);
    if list_state.list_kind.uses_cache() {
        if base_node.is_null() {
            return 0;
        }
        let modification_number = read_modification_number(&base_object);
        if list_state.cache_number == modification_number {
            if list_state.cached_length >= 0 {
                return list_state.cached_length;
            }
        } else {
            list_state.cache_number = modification_number;
            list_state.cached_item = None;
            list_state.cached_length = -1;
        }
    }
    let mut item_count = 0;
    match &list_state.list_kind {
        ListKind::NodeSet(node_items) => item_count = node_items.len() as i64,
        ListKind::Entities | ListKind::Notations => {
            let hash_table = read_dtd_table(
                base_node,
                matches!(list_state.list_kind, ListKind::Entities),
            );
            if !hash_table.is_null() {
                // SAFETY: a live hash table.
                item_count = unsafe { libxml2_sys::xmlHashSize(hash_table) } as i64;
            }
        }
        _ if base_node.is_null() => {}
        ListKind::Attributes => {
            // SAFETY: walking the attributes of a live element.
            unsafe {
                let mut attribute_node = (*base_node).properties;
                while !attribute_node.is_null() {
                    item_count += 1;
                    attribute_node = (*attribute_node).next;
                }
            }
        }
        ListKind::ChildNodes => {
            let mut child_node = find_first_child(base_node);
            while !child_node.is_null() {
                item_count += 1;
                // SAFETY: a live sibling.
                child_node = unsafe { (*child_node).next };
            }
        }
        ListKind::TagName {
            namespace_bytes,
            local_bytes,
        } => {
            find_element_by_tag_name(
                base_node,
                find_container_first_child(base_node),
                namespace_bytes.as_deref(),
                local_bytes,
                &mut item_count,
                i64::MAX - 1,
            );
        }
    }
    if list_state.list_kind.uses_cache() {
        list_state.cached_length = item_count;
    }
    item_count
}

/// The `length` property and `count()`.
pub(crate) fn read_list_length(
    _native_context: &mut dyn NativeContext,
    list_object: &DomObject,
) -> i64 {
    match &mut *list_object.read_payload().list_state.borrow_mut() {
        Some(list_state) => compute_list_length(list_state),
        None => 0,
    }
}

/// The item at `item_index` (php-src's `get_item` handlers), as a PHP
/// value (null when there is none).
pub(crate) fn read_list_item(
    native_context: &mut dyn NativeContext,
    list_object: &DomObject,
    item_index: i64,
) -> NativeResult {
    let list_kind;
    let base_node;
    let base_object;
    let mut start_node = std::ptr::null_mut();
    let mut relative_index = item_index;
    {
        let list_state_guard = list_object.read_payload().list_state.borrow();
        let Some(list_state) = &*list_state_guard else {
            return Ok(PhpValue::Null);
        };
        list_kind = list_state.list_kind.clone();
        (base_node, base_object) = read_base_node(list_state);
        // php-src's `dom_obj_map_get_start_point()`: continue from the
        // cached item when the tree hasn't changed.
        if list_kind.uses_cache()
            && !base_node.is_null()
            && let Some((cached_object, cached_index)) = &list_state.cached_item
            && item_index >= *cached_index
            && list_state.cache_number == read_modification_number(&base_object)
            && let Some(cached_dom) = DomObject::find_dom_object(cached_object)
            && !cached_dom.get_node().is_null()
        {
            start_node = cached_dom.get_node();
            relative_index -= *cached_index;
        }
    }
    let creator_object = base_object.as_ref();
    let item_node: *mut xmlNode = match &list_kind {
        ListKind::NodeSet(node_items) => {
            return Ok(usize::try_from(item_index)
                .ok()
                .and_then(|item_index| node_items.get(item_index).cloned())
                .unwrap_or(PhpValue::Null));
        }
        ListKind::Entities => find_hash_entry(read_dtd_table(base_node, true), item_index),
        ListKind::Notations => {
            let notation_pointer = find_hash_entry(read_dtd_table(base_node, false), item_index);
            if notation_pointer.is_null() {
                std::ptr::null_mut()
            } else {
                create_notation_node(notation_pointer.cast())
            }
        }
        _ if base_node.is_null() || item_index < 0 => std::ptr::null_mut(),
        ListKind::Attributes => {
            // SAFETY: walking the attributes of a live element.
            unsafe {
                let mut attribute_node = (*base_node).properties.cast::<xmlNode>();
                let mut remaining_count = item_index;
                while remaining_count > 0 && !attribute_node.is_null() {
                    attribute_node = (*attribute_node).next;
                    remaining_count -= 1;
                }
                attribute_node
            }
        }
        ListKind::ChildNodes => {
            let mut child_node = if start_node.is_null() {
                find_first_child(base_node)
            } else {
                start_node
            };
            while relative_index > 0 && !child_node.is_null() {
                // SAFETY: a live sibling.
                child_node = unsafe { (*child_node).next };
                relative_index -= 1;
            }
            child_node
        }
        ListKind::TagName {
            namespace_bytes,
            local_bytes,
        } => {
            let mut found_count = 0;
            let search_start = if start_node.is_null() {
                find_container_first_child(base_node)
            } else {
                start_node
            };
            find_element_by_tag_name(
                base_node,
                search_start,
                namespace_bytes.as_deref(),
                local_bytes,
                &mut found_count,
                relative_index,
            )
        }
    };
    let item_value = create_node_value(native_context, item_node, creator_object)?;
    if list_kind.uses_cache()
        && let PhpValue::Object(item_object) = &item_value
        && let Some(list_state) = &mut *list_object.read_payload().list_state.borrow_mut()
    {
        let modification_number = read_modification_number(&base_object);
        if list_state.cache_number != modification_number {
            list_state.cache_number = modification_number;
            list_state.cached_length = -1;
        }
        list_state.cached_item = Some((item_object.clone(), item_index));
    }
    Ok(item_value)
}

/// php-src's `get_ns_named_item` handlers.
fn find_named_item(
    list_state: &ListState,
    item_name: &[u8],
    namespace_bytes: Option<&[u8]>,
) -> *mut xmlNode {
    let (base_node, _) = read_base_node(list_state);
    let name_c = make_c_text(item_name);
    match &list_state.list_kind {
        ListKind::Entities => {
            let hash_table = read_dtd_table(base_node, true);
            if hash_table.is_null() {
                return std::ptr::null_mut();
            }
            // SAFETY: a live hash table.
            unsafe { libxml2_sys::xmlHashLookup(hash_table, name_c.as_ptr().cast()).cast() }
        }
        ListKind::Notations => {
            let hash_table = read_dtd_table(base_node, false);
            if hash_table.is_null() {
                return std::ptr::null_mut();
            }
            // SAFETY: a live hash table.
            let notation_pointer =
                unsafe { libxml2_sys::xmlHashLookup(hash_table, name_c.as_ptr().cast()) };
            if notation_pointer.is_null() {
                std::ptr::null_mut()
            } else {
                create_notation_node(notation_pointer.cast())
            }
        }
        ListKind::Attributes if !base_node.is_null() => {
            // SAFETY: a live element.
            unsafe {
                match namespace_bytes {
                    Some(namespace_bytes) => {
                        let namespace_c = make_c_text(namespace_bytes);
                        let item_node = libxml2_sys::xmlHasNsProp(
                            base_node,
                            name_c.as_ptr().cast(),
                            namespace_c.as_ptr().cast(),
                        );
                        if !item_node.is_null()
                            && (*item_node).type_ == libxml2_sys::XML_ATTRIBUTE_DECL
                        {
                            return std::ptr::null_mut();
                        }
                        item_node.cast()
                    }
                    None => libxml2_sys::xmlHasProp(base_node, name_c.as_ptr().cast()).cast(),
                }
            }
        }
        _ => std::ptr::null_mut(),
    }
}

fn read_this_list(native_context: &mut dyn NativeContext) -> Result<DomObject, NativeError> {
    read_this_object(native_context)
}

// ---- DOMNodeList ----

pub(crate) fn run_list_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let list_object = read_this_list(native_context)?;
    Ok(PhpValue::Int(read_list_length(
        native_context,
        &list_object,
    )))
}

pub(crate) fn run_list_item(native_context: &mut dyn NativeContext) -> NativeResult {
    let list_object = read_this_list(native_context)?;
    let item_index = native_context.read_int_argument(0);
    read_list_item(native_context, &list_object, item_index)
}

pub(crate) fn run_list_get_iterator(native_context: &mut dyn NativeContext) -> NativeResult {
    let list_object = read_this_list(native_context)?;
    let iterator_object = create_internal_iterator(
        native_context,
        Box::new(ListCursor::create_cursor(list_object.object_handle.clone())),
    )?;
    Ok(PhpValue::Object(iterator_object))
}

// ---- DOMNamedNodeMap ----

pub(crate) fn run_map_item(native_context: &mut dyn NativeContext) -> NativeResult {
    let list_object = read_this_list(native_context)?;
    let item_index = native_context.read_int_argument(0);
    if item_index < 0 || item_index > i32::MAX as i64 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "index",
            &format!("must be between 0 and {}", i32::MAX),
        ));
    }
    read_list_item(native_context, &list_object, item_index)
}

pub(crate) fn run_map_get_named_item(native_context: &mut dyn NativeContext) -> NativeResult {
    let list_object = read_this_list(native_context)?;
    let item_name = native_context.read_string_argument(0);
    let (item_node, base_object) = {
        let list_state_guard = list_object.read_payload().list_state.borrow();
        let Some(list_state) = &*list_state_guard else {
            return Ok(PhpValue::Null);
        };
        (
            find_named_item(list_state, item_name.get_byte_slice(), None),
            read_base_node(list_state).1,
        )
    };
    create_node_value(native_context, item_node, base_object.as_ref())
}

pub(crate) fn run_map_get_named_item_ns(native_context: &mut dyn NativeContext) -> NativeResult {
    let list_object = read_this_list(native_context)?;
    let namespace_text = native_context.read_optional_string_argument(0);
    let item_name = native_context.read_string_argument(1);
    let (item_node, base_object) = {
        let list_state_guard = list_object.read_payload().list_state.borrow();
        let Some(list_state) = &*list_state_guard else {
            return Ok(PhpValue::Null);
        };
        (
            find_named_item(
                list_state,
                item_name.get_byte_slice(),
                namespace_text
                    .as_ref()
                    .map(|namespace_text| namespace_text.get_byte_slice()),
            ),
            read_base_node(list_state).1,
        )
    };
    create_node_value(native_context, item_node, base_object.as_ref())
}

// ---- iteration (dom_iterators.c) ----

/// php-src's `php_dom_iterator`.
struct ListCursor {
    list_object: ObjectHandle,
    current_value: PhpValue,
    item_index: i64,
    /// Whether the first item was read (php-src reads it when the
    /// iterator is made, and can't rewind after moving on).
    has_started: bool,
}

impl ListCursor {
    fn create_cursor(list_object: ObjectHandle) -> ListCursor {
        ListCursor {
            list_object,
            current_value: PhpValue::Null,
            item_index: 0,
            has_started: false,
        }
    }

    fn read_list_object(&self) -> Option<DomObject> {
        DomObject::find_dom_object(&self.list_object)
    }
}

impl IterationCursor for ListCursor {
    fn rewind_cursor(&mut self, native_context: &mut dyn NativeContext) -> Result<(), NativeError> {
        if self.has_started {
            if self.item_index != 0 {
                return Err(NativeError::create_throw(
                    "Error",
                    "Iterator does not support rewinding",
                ));
            }
            return Ok(());
        }
        self.has_started = true;
        self.item_index = 0;
        self.current_value = match self.read_list_object() {
            Some(list_object) => read_list_item(native_context, &list_object, 0)?,
            None => PhpValue::Null,
        };
        Ok(())
    }

    fn is_cursor_valid(&mut self, _: &mut dyn NativeContext) -> Result<bool, NativeError> {
        Ok(!matches!(self.current_value, PhpValue::Null))
    }

    fn read_cursor_value(&mut self, _: &mut dyn NativeContext) -> NativeResult {
        Ok(self.current_value.clone())
    }

    fn read_cursor_key(&mut self, _: &mut dyn NativeContext) -> NativeResult {
        let is_named = self.read_list_object().is_some_and(|list_object| {
            list_object
                .read_payload()
                .list_state
                .borrow()
                .as_ref()
                .is_some_and(|list_state| list_state.list_kind.is_named_map())
        });
        if !is_named {
            return Ok(PhpValue::Int(self.item_index));
        }
        let PhpValue::Object(current_object) = &self.current_value else {
            return Ok(PhpValue::Null);
        };
        match DomObject::find_dom_object(current_object) {
            Some(current_dom) if !current_dom.get_node().is_null() => {
                // SAFETY: the current item's live node.
                Ok(PhpValue::String(PhpString::from(read_text(unsafe {
                    (*current_dom.get_node()).name
                }))))
            }
            _ => Ok(PhpValue::Null),
        }
    }

    fn move_cursor_forward(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        let PhpValue::Object(current_object) =
            std::mem::replace(&mut self.current_value, PhpValue::Null)
        else {
            return Ok(());
        };
        self.item_index += 1;
        let Some(list_object) = self.read_list_object() else {
            return Ok(());
        };
        let Some(current_dom) = DomObject::find_dom_object(&current_object) else {
            return Ok(());
        };
        let current_node = current_dom.get_node();
        if current_node.is_null() {
            return Ok(());
        }
        let (is_sibling_walk, base_object) = {
            let list_state_guard = list_object.read_payload().list_state.borrow();
            match &*list_state_guard {
                Some(list_state) => (
                    matches!(
                        list_state.list_kind,
                        ListKind::Attributes | ListKind::ChildNodes
                    ),
                    read_base_node(list_state).1,
                ),
                None => (false, None),
            }
        };
        self.current_value = if is_sibling_walk {
            // SAFETY: the current item's live node.
            let next_node = unsafe { (*current_node).next };
            create_node_value(native_context, next_node, base_object.as_ref())?
        } else {
            read_list_item(native_context, &list_object, self.item_index)?
        };
        Ok(())
    }
}

/// The cursor `foreach` over a list uses (php-src's `get_iterator`).
pub(crate) fn create_list_iteration(
    dom_payload: &DomPayload,
    object_handle: &ObjectHandle,
) -> Option<Rc<dyn ObjectPayload>> {
    if !matches!(
        dom_payload.class_family,
        ClassFamily::NodeList | ClassFamily::NamedNodeMap
    ) {
        return None;
    }
    Some(InternalIteratorPayload::create_payload(Box::new(
        ListCursor::create_cursor(object_handle.clone()),
    )))
}

/// `getElementsByTagName()` of `DOMElement` and `DOMDocument` (php-src's
/// `dom_element_get_elements_by_tag_name()`).
pub(crate) fn run_get_elements_by_tag_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let qualified_name = native_context.read_string_argument(0);
    if qualified_name.get_length() > i32::MAX as usize {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "qualifiedName",
            "is too long",
        ));
    }
    let this_object = read_this_object(native_context)?;
    create_list_object(
        native_context,
        &this_object,
        ListKind::TagName {
            namespace_bytes: None,
            local_bytes: qualified_name.get_byte_slice().to_vec(),
        },
    )
}

/// `getElementsByTagNameNS()` (php-src's
/// `dom_element_get_elements_by_tag_name_ns()`): a null namespace is the
/// empty one, `*` any.
pub(crate) fn run_get_elements_by_tag_name_ns(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let namespace_text = native_context
        .read_optional_string_argument(0)
        .unwrap_or_else(PhpString::create_empty);
    let local_name = native_context.read_string_argument(1);
    if namespace_text.get_length() > i32::MAX as usize {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "namespace",
            "is too long",
        ));
    }
    if local_name.get_length() > i32::MAX as usize {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "localName",
            "is too long",
        ));
    }
    let this_object = read_this_object(native_context)?;
    create_list_object(
        native_context,
        &this_object,
        ListKind::TagName {
            namespace_bytes: Some(namespace_text.get_byte_slice().to_vec()),
            local_bytes: local_name.get_byte_slice().to_vec(),
        },
    )
}

/// php-src's `dom_nodemap_or_nodelist_process_offset_as_named()`: the
/// integer offset, or `None` for a non-numeric string.
fn read_list_offset(
    native_context: &mut dyn NativeContext,
    offset_value: &PhpValue,
) -> Option<i64> {
    match offset_value {
        PhpValue::String(offset_text) => {
            let offset_text = String::from_utf8_lossy(offset_text.get_byte_slice()).into_owned();
            let trimmed_text = offset_text.trim_matches(|text_char: char| {
                matches!(text_char, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}')
            });
            if let Ok(integer_value) = trimmed_text.parse::<i64>() {
                return Some(integer_value);
            }
            match trimmed_text.parse::<f64>() {
                Ok(float_value) if float_value.is_finite() && !trimmed_text.is_empty() => {
                    Some(native_context.convert_to_int(&PhpValue::Float(float_value)))
                }
                _ => None,
            }
        }
        other_value => Some(native_context.convert_to_int(other_value)),
    }
}

/// `$list[$offset]` on a `DOMNodeList` or `DOMNamedNodeMap` (php-src's
/// `dom_nodelist_read_dimension()` and `dom_nodemap_read_dimension()`).
pub(crate) fn read_list_dimension(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    offset_value: &PhpValue,
) -> Option<NativeResult> {
    let list_object = DomObject::find_dom_object(object_handle)?;
    let class_family = list_object.read_payload().class_family;
    if !matches!(
        class_family,
        ClassFamily::NodeList | ClassFamily::NamedNodeMap
    ) {
        return None;
    }
    let offset_value = offset_value.resolve_reference();
    match read_list_offset(native_context, &offset_value) {
        None if class_family == ClassFamily::NamedNodeMap => {
            let item_name = match &offset_value {
                PhpValue::String(item_name) => item_name.get_byte_slice().to_vec(),
                _ => Vec::new(),
            };
            let (item_node, base_object) = {
                let list_state_guard = list_object.read_payload().list_state.borrow();
                let Some(list_state) = &*list_state_guard else {
                    return Some(Ok(PhpValue::Null));
                };
                (
                    find_named_item(list_state, &item_name, None),
                    read_base_node(list_state).1,
                )
            };
            Some(create_node_value(
                native_context,
                item_node,
                base_object.as_ref(),
            ))
        }
        None => Some(Ok(PhpValue::Null)),
        Some(item_index) => {
            if class_family == ClassFamily::NamedNodeMap
                && (item_index < 0 || item_index > i32::MAX as i64)
            {
                return Some(Err(NativeError::create_value_error(format!(
                    "must be between 0 and {}",
                    i32::MAX
                ))));
            }
            Some(read_list_item(native_context, &list_object, item_index))
        }
    }
}
