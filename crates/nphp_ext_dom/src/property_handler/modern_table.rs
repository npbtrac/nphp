//! The property tables of the modern `Dom\` classes, in php-src's order
//! (`php_dom.c`'s `dom_modern_*_prop_handlers`), with the readers and
//! writers only the modern DOM has.

use std::sync::OnceLock;

use super::*;

const MODERN_NODE_ITEMS: &[PropertyEntry] = &[
    make_entry("nodeType", "Dom\\Node", read_node_type),
    make_entry("nodeName", "Dom\\Node", read_node_name),
    make_entry("baseURI", "Dom\\Node", read_modern_base_uri),
    make_entry("isConnected", "Dom\\Node", read_is_connected),
    make_entry("ownerDocument", "Dom\\Node", read_owner_document),
    make_entry("parentNode", "Dom\\Node", read_parent_node),
    make_entry("parentElement", "Dom\\Node", read_parent_element),
    make_entry("childNodes", "Dom\\Node", read_child_nodes),
    make_entry("firstChild", "Dom\\Node", read_first_child),
    make_entry("lastChild", "Dom\\Node", read_last_child),
    make_entry("previousSibling", "Dom\\Node", read_previous_sibling),
    make_entry("nextSibling", "Dom\\Node", read_next_sibling),
    make_entry("nodeValue", "Dom\\Node", read_node_value),
    make_entry("textContent", "Dom\\Node", read_text_content),
];

const WRITABLE_NODE_VALUE: PropertyEntry = make_writable_entry(
    "nodeValue",
    "Dom\\Node",
    read_node_value,
    WriteType::NullableString,
    write_node_value,
);

const WRITABLE_TEXT_CONTENT: PropertyEntry = make_writable_entry(
    "textContent",
    "Dom\\Node",
    read_text_content,
    WriteType::NullableString,
    write_text_content,
);

const MODERN_FRAGMENT_ITEMS: &[PropertyEntry] = &[
    make_entry("children", "Dom\\DocumentFragment", read_children),
    make_entry(
        "firstElementChild",
        "Dom\\DocumentFragment",
        read_first_element_child,
    ),
    make_entry(
        "lastElementChild",
        "Dom\\DocumentFragment",
        read_last_element_child,
    ),
    make_entry(
        "childElementCount",
        "Dom\\DocumentFragment",
        read_child_element_count,
    ),
];

const MODERN_DOCUMENT_ITEMS: &[PropertyEntry] = &[
    make_entry(
        "implementation",
        "Dom\\Document",
        read_modern_implementation,
    ),
    make_writable_entry(
        "URL",
        "Dom\\Document",
        read_document_uri,
        WriteType::StringType,
        write_document_uri,
    ),
    make_writable_entry(
        "documentURI",
        "Dom\\Document",
        read_document_uri,
        WriteType::StringType,
        write_document_uri,
    ),
    make_writable_entry(
        "characterSet",
        "Dom\\Document",
        read_document_encoding,
        WriteType::StringType,
        write_html_encoding,
    ),
    make_writable_entry(
        "charset",
        "Dom\\Document",
        read_document_encoding,
        WriteType::StringType,
        write_html_encoding,
    ),
    make_writable_entry(
        "inputEncoding",
        "Dom\\Document",
        read_document_encoding,
        WriteType::StringType,
        write_html_encoding,
    ),
    make_entry("doctype", "Dom\\Document", read_document_doctype),
    make_entry("documentElement", "Dom\\Document", read_document_element),
    make_entry("children", "Dom\\Document", read_children),
    make_entry(
        "firstElementChild",
        "Dom\\Document",
        read_first_element_child,
    ),
    make_entry("lastElementChild", "Dom\\Document", read_last_element_child),
    make_entry(
        "childElementCount",
        "Dom\\Document",
        read_child_element_count,
    ),
    make_writable_entry(
        "body",
        "Dom\\Document",
        read_document_body,
        WriteType::NullableHtmlElement,
        write_document_body,
    ),
    make_entry("head", "Dom\\Document", read_document_head),
    make_writable_entry(
        "title",
        "Dom\\Document",
        read_document_title,
        WriteType::StringType,
        write_document_title,
    ),
];

const MODERN_XML_DOCUMENT_ITEMS: &[PropertyEntry] = &[
    make_entry("xmlEncoding", "Dom\\XMLDocument", read_document_encoding),
    make_writable_entry(
        "xmlStandalone",
        "Dom\\XMLDocument",
        read_document_standalone,
        WriteType::BoolType,
        write_document_standalone,
    ),
    make_writable_entry(
        "xmlVersion",
        "Dom\\XMLDocument",
        read_document_version,
        WriteType::StringType,
        write_document_version,
    ),
    make_writable_entry(
        "formatOutput",
        "Dom\\XMLDocument",
        read_format_output,
        WriteType::BoolType,
        write_format_output,
    ),
];

const MODERN_CHARACTER_DATA_ITEMS: &[PropertyEntry] = &[
    make_writable_entry(
        "data",
        "Dom\\CharacterData",
        read_character_data,
        WriteType::StringType,
        write_character_data,
    ),
    make_entry("length", "Dom\\CharacterData", read_character_length),
    make_entry(
        "previousElementSibling",
        "Dom\\CharacterData",
        read_previous_element_sibling,
    ),
    make_entry(
        "nextElementSibling",
        "Dom\\CharacterData",
        read_next_element_sibling,
    ),
];

const MODERN_ATTR_ITEMS: &[PropertyEntry] = &[
    make_entry("namespaceURI", "Dom\\Attr", read_namespace_uri),
    make_entry("prefix", "Dom\\Attr", read_modern_prefix),
    make_entry("localName", "Dom\\Attr", read_local_name),
    make_entry("name", "Dom\\Attr", read_attr_name),
    make_writable_entry(
        "value",
        "Dom\\Attr",
        read_attr_value,
        WriteType::StringType,
        write_attr_value,
    ),
    make_entry("ownerElement", "Dom\\Attr", read_owner_element),
    make_entry("specified", "Dom\\Attr", read_attr_specified),
];

const MODERN_ELEMENT_ITEMS: &[PropertyEntry] = &[
    make_entry("namespaceURI", "Dom\\Element", read_namespace_uri),
    make_entry("prefix", "Dom\\Element", read_modern_prefix),
    make_entry("localName", "Dom\\Element", read_local_name),
    make_entry("tagName", "Dom\\Element", read_tag_name),
    make_writable_entry(
        "id",
        "Dom\\Element",
        read_element_id,
        WriteType::StringType,
        write_element_id,
    ),
    make_writable_entry(
        "className",
        "Dom\\Element",
        read_class_name,
        WriteType::StringType,
        write_class_name,
    ),
    make_entry(
        "classList",
        "Dom\\Element",
        crate::token_list::read_class_list,
    ),
    make_entry("attributes", "Dom\\Element", read_node_attributes),
    make_entry("children", "Dom\\Element", read_children),
    make_entry(
        "firstElementChild",
        "Dom\\Element",
        read_first_element_child,
    ),
    make_entry("lastElementChild", "Dom\\Element", read_last_element_child),
    make_entry(
        "childElementCount",
        "Dom\\Element",
        read_child_element_count,
    ),
    make_entry(
        "previousElementSibling",
        "Dom\\Element",
        read_previous_element_sibling,
    ),
    make_entry(
        "nextElementSibling",
        "Dom\\Element",
        read_next_element_sibling,
    ),
    make_writable_entry(
        "innerHTML",
        "Dom\\Element",
        crate::inner_html::read_inner_html,
        WriteType::StringType,
        crate::inner_html::write_inner_html,
    ),
    make_writable_entry(
        "outerHTML",
        "Dom\\Element",
        crate::inner_html::read_outer_html,
        WriteType::StringType,
        crate::inner_html::write_outer_html,
    ),
    make_writable_entry(
        "substitutedNodeValue",
        "Dom\\Element",
        read_substituted_node_value,
        WriteType::StringType,
        write_substituted_node_value,
    ),
];

const MODERN_DOCUMENT_TYPE_ITEMS: &[PropertyEntry] = &[
    make_entry("name", "Dom\\DocumentType", read_doctype_name),
    make_entry("entities", "Dom\\DocumentType", read_doctype_entities),
    make_entry("notations", "Dom\\DocumentType", read_doctype_notations),
    make_entry("publicId", "Dom\\DocumentType", read_doctype_public_id),
    make_entry("systemId", "Dom\\DocumentType", read_doctype_system_id),
    make_entry("internalSubset", "Dom\\DocumentType", read_internal_subset),
];

const MODERN_NOTATION_ITEMS: &[PropertyEntry] = &[
    make_entry("publicId", "Dom\\Notation", read_notation_public_id),
    make_entry("systemId", "Dom\\Notation", read_notation_system_id),
];

const MODERN_ENTITY_ITEMS: &[PropertyEntry] = &[
    make_entry("publicId", "Dom\\Entity", read_entity_public_id),
    make_entry("systemId", "Dom\\Entity", read_entity_system_id),
    make_entry("notationName", "Dom\\Entity", read_entity_notation_name),
];

const MODERN_PROCESSING_INSTRUCTION_ITEMS: &[PropertyEntry] = &[
    make_entry("target", "Dom\\ProcessingInstruction", read_pi_target),
    make_writable_entry(
        "data",
        "Dom\\ProcessingInstruction",
        read_character_data,
        WriteType::StringType,
        write_character_data,
    ),
];

const MODERN_LIST_ITEMS: &[PropertyEntry] = &[make_entry(
    "length",
    "Dom\\NodeList",
    read_list_length_value,
)];

const MODERN_TOKEN_LIST_ITEMS: &[PropertyEntry] = &[
    make_entry(
        "length",
        "Dom\\TokenList",
        crate::token_list::read_token_list_length,
    ),
    make_writable_entry(
        "value",
        "Dom\\TokenList",
        crate::token_list::read_token_list_value,
        WriteType::StringType,
        crate::token_list::write_token_list_value,
    ),
];

/// The table with `overridden_entry` in place of the entry of its name.
fn override_entry(entry_items: &mut [PropertyEntry], overridden_entry: PropertyEntry) {
    if let Some(existing_entry) = entry_items
        .iter_mut()
        .find(|existing_entry| existing_entry.property_name == overridden_entry.property_name)
    {
        *existing_entry = overridden_entry;
    }
}

/// The modern property table of a class family (and node, for the two
/// document classes).
pub(super) fn find_modern_table(
    class_family: ClassFamily,
    node_pointer: *mut xmlNode,
) -> &'static [PropertyEntry] {
    static FRAGMENT_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static DOCUMENT_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static XML_DOCUMENT_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static CHARACTER_DATA_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static TEXT_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static ATTR_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static ELEMENT_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static DOCUMENT_TYPE_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static NOTATION_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static ENTITY_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static REFERENCE_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    static INSTRUCTION_TABLE: OnceLock<Vec<PropertyEntry>> = OnceLock::new();
    let make_character_items = || {
        let mut character_items = merge_entry_items(MODERN_CHARACTER_DATA_ITEMS, MODERN_NODE_ITEMS);
        override_entry(&mut character_items, WRITABLE_NODE_VALUE);
        override_entry(&mut character_items, WRITABLE_TEXT_CONTENT);
        character_items
    };
    match class_family {
        ClassFamily::DocumentFragment => FRAGMENT_TABLE.get_or_init(|| {
            let mut fragment_items = merge_entry_items(MODERN_FRAGMENT_ITEMS, MODERN_NODE_ITEMS);
            override_entry(&mut fragment_items, WRITABLE_TEXT_CONTENT);
            fragment_items
        }),
        ClassFamily::Document => {
            // SAFETY: a live node or null.
            let is_xml_document = !node_pointer.is_null()
                && unsafe { (*node_pointer).type_ } == libxml2_sys::XML_DOCUMENT_NODE;
            let document_items = DOCUMENT_TABLE
                .get_or_init(|| merge_entry_items(MODERN_DOCUMENT_ITEMS, MODERN_NODE_ITEMS));
            if is_xml_document {
                XML_DOCUMENT_TABLE
                    .get_or_init(|| merge_entry_items(MODERN_XML_DOCUMENT_ITEMS, document_items))
            } else {
                document_items
            }
        }
        ClassFamily::NodeList | ClassFamily::NamedNodeMap => MODERN_LIST_ITEMS,
        ClassFamily::TokenList => MODERN_TOKEN_LIST_ITEMS,
        ClassFamily::CharacterData => CHARACTER_DATA_TABLE.get_or_init(make_character_items),
        ClassFamily::Text => TEXT_TABLE.get_or_init(|| {
            merge_entry_items(
                &[make_entry("wholeText", "Dom\\Text", read_whole_text)],
                &make_character_items(),
            )
        }),
        ClassFamily::ProcessingInstruction => INSTRUCTION_TABLE.get_or_init(|| {
            merge_entry_items(MODERN_PROCESSING_INSTRUCTION_ITEMS, &make_character_items())
        }),
        ClassFamily::Attr => ATTR_TABLE.get_or_init(|| {
            let mut attr_items = merge_entry_items(MODERN_ATTR_ITEMS, MODERN_NODE_ITEMS);
            override_entry(&mut attr_items, WRITABLE_NODE_VALUE);
            override_entry(&mut attr_items, WRITABLE_TEXT_CONTENT);
            attr_items
        }),
        ClassFamily::Element => ELEMENT_TABLE.get_or_init(|| {
            let mut element_items = merge_entry_items(MODERN_ELEMENT_ITEMS, MODERN_NODE_ITEMS);
            override_entry(&mut element_items, WRITABLE_TEXT_CONTENT);
            element_items
        }),
        ClassFamily::DocumentType => DOCUMENT_TYPE_TABLE
            .get_or_init(|| merge_entry_items(MODERN_DOCUMENT_TYPE_ITEMS, MODERN_NODE_ITEMS)),
        ClassFamily::Notation => NOTATION_TABLE
            .get_or_init(|| merge_entry_items(MODERN_NOTATION_ITEMS, MODERN_NODE_ITEMS)),
        ClassFamily::Entity => {
            ENTITY_TABLE.get_or_init(|| merge_entry_items(MODERN_ENTITY_ITEMS, MODERN_NODE_ITEMS))
        }
        ClassFamily::EntityReference => REFERENCE_TABLE.get_or_init(|| {
            MODERN_NODE_ITEMS
                .iter()
                .map(|node_entry| match node_entry.property_name {
                    "firstChild" | "lastChild" => {
                        make_entry(node_entry.property_name, "Dom\\Node", read_reference_child)
                    }
                    "textContent" => make_entry("textContent", "Dom\\Node", read_reference_text),
                    "childNodes" => {
                        make_entry("childNodes", "Dom\\Node", read_reference_child_nodes)
                    }
                    _ => *node_entry,
                })
                .collect()
        }),
        ClassFamily::Node => MODERN_NODE_ITEMS,
        ClassFamily::NamespaceNode | ClassFamily::XPath | ClassFamily::Implementation => {
            find_entry_table(class_family)
        }
    }
}

/// php-src's `dom_modern_node_base_uri_read()`.
fn read_modern_base_uri(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    unsafe {
        if let Some(base_bytes) = take_text(libxml2_sys::xmlNodeGetBase(
            (*node_pointer).doc,
            node_pointer,
        )) {
            return Ok(PhpValue::String(PhpString::from(base_bytes)));
        }
        let document_pointer = (*node_pointer).doc;
        if !document_pointer.is_null() && !(*document_pointer).URL.is_null() {
            return Ok(make_text_value((*document_pointer).URL));
        }
    }
    Ok(PhpValue::String(PhpString::from("about:blank")))
}

/// php-src's `dom_modern_node_prefix_read()`.
fn read_modern_prefix(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    // SAFETY: a live node.
    unsafe {
        let namespace_pointer = (*node_pointer).ns;
        if namespace_pointer.is_null() {
            return Ok(PhpValue::Null);
        }
        Ok(make_nullable_text((*namespace_pointer).prefix))
    }
}

fn read_modern_implementation(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    read_property_node(native_context, dom_object)?;
    // One object per document, remembered by id (php-src keeps it in the
    // document object; a strong link here would be a cycle).
    let cached_id = dom_object.read_payload().class_list_id.get();
    if cached_id != 0
        && let Some(cached_object) =
            nphp_ext_api::nphp_runtime::php_object::find_live_object(cached_id)
        && let Some(cached_dom) = DomObject::find_dom_object(&cached_object)
        && cached_dom
            .read_payload()
            .parent_object
            .borrow()
            .as_ref()
            .is_some_and(|parent_handle| {
                parent_handle.get_object_id() == dom_object.object_handle.get_object_id()
            })
    {
        return Ok(PhpValue::Object(cached_object));
    }
    let implementation_object = native_context.create_bare_object("Dom\\Implementation")?;
    if let Some(implementation_dom) = DomObject::find_dom_object(&implementation_object) {
        *implementation_dom.read_payload().parent_object.borrow_mut() =
            Some(dom_object.object_handle.clone());
    }
    dom_object
        .read_payload()
        .class_list_id
        .set(implementation_object.get_object_id());
    Ok(PhpValue::Object(implementation_object))
}

/// php-src's `dom_parent_node_children_read()`.
fn read_children(native_context: &mut dyn NativeContext, dom_object: &DomObject) -> NativeResult {
    read_property_node(native_context, dom_object)?;
    create_list_object(native_context, dom_object, ListKind::ChildElements)
}

/// php-src's `dom_html_document_encoding_write()`: an encoding lexbor
/// knows, by its canonical name.
fn write_html_encoding(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    let PhpValue::String(encoding_text) = new_value else {
        return Err(NativeError::create_value_error("Invalid document encoding"));
    };
    let encoding_bytes = encoding_text.get_byte_slice();
    // SAFETY: lexbor's lookup of a byte string.
    let canonical_name = unsafe {
        nphp_lexbor_sys::nphp_html_find_encoding(
            crate::dom_object::read_byte_pointer(encoding_bytes),
            encoding_bytes.len(),
        )
    };
    if canonical_name.is_null() {
        return Err(NativeError::create_value_error("Invalid document encoding"));
    }
    // SAFETY: a live document; the name is a NUL-terminated string.
    unsafe {
        if !(*document_pointer).encoding.is_null() {
            libxml2_sys::nphp_xml_free((*document_pointer).encoding as *mut _);
        }
        (*document_pointer).encoding = libxml2_sys::xmlStrdup(canonical_name.cast());
    }
    Ok(())
}

/// php-src's `dom_html_document_element_read_raw()`: the first child of
/// the HTML root element with an accepted name.
pub(crate) fn find_html_root_child(
    document_pointer: *mut xmlDoc,
    accepted_names: &[&[u8]],
) -> *mut xmlNode {
    // SAFETY: walking a live document.
    unsafe {
        let root_node = libxml2_sys::xmlDocGetRootElement(document_pointer);
        if root_node.is_null()
            || !crate::namespace_map::is_html_element(root_node)
            || read_text((*root_node).name) != b"html"
        {
            return std::ptr::null_mut();
        }
        let mut child_node = (*root_node).children;
        while !child_node.is_null() {
            if (*child_node).type_ == libxml2_sys::XML_ELEMENT_NODE
                && crate::namespace_map::is_html_element(child_node)
                && accepted_names.contains(&read_text((*child_node).name))
            {
                return child_node;
            }
            child_node = (*child_node).next;
        }
    }
    std::ptr::null_mut()
}

const BODY_NAME_ITEMS: &[&[u8]] = &[b"body", b"frameset"];

fn read_document_body(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    let body_node = find_html_root_child(document_pointer, BODY_NAME_ITEMS);
    create_node_value(native_context, body_node, Some(dom_object))
}

fn read_document_head(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    let head_node = find_html_root_child(document_pointer, &[b"head"]);
    create_node_value(native_context, head_node, Some(dom_object))
}

/// php-src's `dom_html_document_body_write()`.
fn write_document_body(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    let new_node = match &new_value {
        PhpValue::Object(new_object) => DomObject::find_dom_object(new_object)
            .map(|new_dom| new_dom.get_node())
            .unwrap_or(std::ptr::null_mut()),
        _ => std::ptr::null_mut(),
    };
    // SAFETY: a live node.
    if new_node.is_null() || !BODY_NAME_ITEMS.contains(&read_text(unsafe { (*new_node).name })) {
        return Err(crate::dom_object::create_dom_exception(
            native_context,
            crate::dom_object::HIERARCHY_REQUEST_ERR,
            "The new body must either be a body or a frameset tag",
        ));
    }
    let current_body = find_html_root_child(document_pointer, BODY_NAME_ITEMS);
    if current_body == new_node {
        return Ok(());
    }
    // SAFETY: live nodes of live documents.
    unsafe {
        if !current_body.is_null() {
            crate::modern_tree::adopt_modern_node(new_node, dom_object, document_pointer);
            let old_node = libxml2_sys::xmlReplaceNode(current_body, new_node);
            if !old_node.is_null() && (*old_node)._private.is_null() {
                nphp_ext_libxml::free_node_resource(old_node);
            }
            dom_object.invalidate_list_cache();
            return Ok(());
        }
        let root_node = libxml2_sys::xmlDocGetRootElement(document_pointer);
        if root_node.is_null() {
            return Err(crate::dom_object::create_dom_exception(
                native_context,
                crate::dom_object::HIERARCHY_REQUEST_ERR,
                "A body can only be set if there is a document element",
            ));
        }
        crate::modern_tree::adopt_modern_node(new_node, dom_object, document_pointer);
        libxml2_sys::xmlAddChild(root_node, new_node);
    }
    dom_object.invalidate_list_cache();
    Ok(())
}

/// php-src's `dom_get_child_text_content()`.
fn read_child_text(node_pointer: *mut xmlNode) -> Vec<u8> {
    let mut content_bytes = Vec::new();
    // SAFETY: walking a live element's children.
    unsafe {
        let mut child_node = (*node_pointer).children;
        while !child_node.is_null() {
            if ((*child_node).type_ == libxml2_sys::XML_TEXT_NODE
                || (*child_node).type_ == libxml2_sys::XML_CDATA_SECTION_NODE)
                && !(*child_node).content.is_null()
            {
                content_bytes.extend_from_slice(read_text((*child_node).content));
            }
            child_node = (*child_node).next;
        }
    }
    content_bytes
}

/// php-src's `dom_get_title_element()`.
fn find_title_element(document_pointer: *mut xmlDoc) -> *mut xmlNode {
    // SAFETY: walking a live document.
    unsafe {
        let mut current_node = (*document_pointer).children;
        while !current_node.is_null() {
            if (*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE
                && crate::namespace_map::is_html_element(current_node)
                && read_text((*current_node).name) == b"title"
            {
                return current_node;
            }
            current_node = crate::tree_edit::find_next_in_tree(current_node, std::ptr::null_mut());
        }
    }
    std::ptr::null_mut()
}

/// php-src's `dom_get_svg_title_element()`.
fn find_svg_title(svg_node: *mut xmlNode) -> *mut xmlNode {
    // SAFETY: walking a live element's children.
    unsafe {
        let mut child_node = (*svg_node).children;
        while !child_node.is_null() {
            if (*child_node).type_ == libxml2_sys::XML_ELEMENT_NODE
                && crate::namespace_map::has_namespace_uri(
                    child_node,
                    crate::namespace_map::SVG_NAMESPACE_URI,
                )
                && read_text((*child_node).name) == b"title"
            {
                return child_node;
            }
            child_node = (*child_node).next;
        }
    }
    std::ptr::null_mut()
}

fn is_svg_root(root_node: *mut xmlNode) -> bool {
    crate::namespace_map::has_namespace_uri(root_node, crate::namespace_map::SVG_NAMESPACE_URI)
        // SAFETY: a live element.
        && read_text(unsafe { (*root_node).name }) == b"svg"
}

/// php-src's `dom_strip_and_collapse_ascii_whitespace()`.
pub(crate) fn collapse_ascii_whitespace(text_bytes: &[u8]) -> Vec<u8> {
    let mut collapsed_bytes = Vec::with_capacity(text_bytes.len());
    for word_bytes in text_bytes
        .split(|text_byte| matches!(text_byte, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c'))
        .filter(|word_bytes| !word_bytes.is_empty())
    {
        if !collapsed_bytes.is_empty() {
            collapsed_bytes.push(b' ');
        }
        collapsed_bytes.extend_from_slice(word_bytes);
    }
    collapsed_bytes
}

fn read_document_title(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    // SAFETY: a live document.
    let root_node = unsafe { libxml2_sys::xmlDocGetRootElement(document_pointer) };
    if root_node.is_null() {
        return Ok(PhpValue::String(PhpString::create_empty()));
    }
    let title_node = if is_svg_root(root_node) {
        find_svg_title(root_node)
    } else {
        find_title_element(document_pointer)
    };
    let title_bytes = if title_node.is_null() {
        Vec::new()
    } else {
        read_child_text(title_node)
    };
    Ok(PhpValue::String(PhpString::from(
        collapse_ascii_whitespace(&title_bytes),
    )))
}

/// php-src's `dom_string_replace_all()`.
fn replace_with_text(document_pointer: *mut xmlDoc, element_node: *mut xmlNode, text_bytes: &[u8]) {
    remove_all_children(element_node);
    let text_c = make_c_text(text_bytes);
    // SAFETY: a live element of the document.
    unsafe {
        let text_node = libxml2_sys::xmlNewDocText(document_pointer, text_c.as_ptr().cast());
        libxml2_sys::xmlAddChild(element_node, text_node);
    }
}

fn write_document_title(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let document_pointer = read_document_pointer(native_context, dom_object)?;
    let title_bytes = match &new_value {
        PhpValue::String(title_text) => title_text.get_byte_slice().to_vec(),
        _ => Vec::new(),
    };
    dom_object.invalidate_list_cache();
    // SAFETY: a live document and its elements.
    unsafe {
        let root_node = libxml2_sys::xmlDocGetRootElement(document_pointer);
        if root_node.is_null() {
            return Ok(());
        }
        if is_svg_root(root_node) {
            let mut element_node = find_svg_title(root_node);
            if element_node.is_null() {
                let mut namespace_pointer = (*root_node).ns;
                if !(*namespace_pointer).prefix.is_null() {
                    namespace_pointer = crate::namespace_map::find_mapped_namespace(
                        document_pointer,
                        None,
                        Some(crate::namespace_map::SVG_NAMESPACE_URI),
                    );
                }
                element_node = libxml2_sys::xmlNewDocNode(
                    document_pointer,
                    namespace_pointer,
                    c"title".as_ptr().cast(),
                    std::ptr::null(),
                );
                if element_node.is_null() {
                    return Err(crate::dom_object::create_dom_exception(
                        native_context,
                        INVALID_STATE_ERR,
                        "Invalid State Error",
                    ));
                }
                if (*root_node).children.is_null() {
                    (*root_node).last = element_node;
                } else {
                    (*element_node).next = (*root_node).children;
                    (*(*root_node).children).prev = element_node;
                }
                (*root_node).children = element_node;
                (*element_node).parent = root_node;
            }
            replace_with_text(document_pointer, element_node, &title_bytes);
        } else if crate::namespace_map::is_html_element(root_node) {
            let title_node = find_title_element(document_pointer);
            let head_node = find_html_root_child(document_pointer, &[b"head"]);
            if title_node.is_null() && head_node.is_null() {
                return Ok(());
            }
            let mut element_node = title_node;
            if element_node.is_null() {
                element_node = libxml2_sys::xmlNewDocNode(
                    document_pointer,
                    crate::namespace_map::find_html_namespace(document_pointer),
                    c"title".as_ptr().cast(),
                    std::ptr::null(),
                );
                if element_node.is_null() {
                    return Err(crate::dom_object::create_dom_exception(
                        native_context,
                        INVALID_STATE_ERR,
                        "Invalid State Error",
                    ));
                }
                libxml2_sys::xmlAddChild(head_node, element_node);
            }
            replace_with_text(document_pointer, element_node, &title_bytes);
        }
    }
    Ok(())
}

/// php-src's `dom_modern_element_substituted_node_value_read()`: the
/// text content with entities substituted.
fn read_substituted_node_value(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let node_pointer = read_property_node(native_context, dom_object)?;
    Ok(read_node_content(node_pointer, false))
}

/// php-src's `dom_modern_element_substituted_node_value_write()`.
fn write_substituted_node_value(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let node_pointer = read_property_node(native_context, dom_object)?;
    let value_bytes = match &new_value {
        PhpValue::String(value_text) => value_text.get_byte_slice().to_vec(),
        _ => Vec::new(),
    };
    dom_object.invalidate_list_cache();
    remove_all_children(node_pointer);
    // SAFETY: a live element.
    unsafe {
        libxml2_sys::xmlNodeSetContentLen(
            node_pointer,
            crate::dom_object::read_byte_pointer(&value_bytes),
            value_bytes.len() as i32,
        );
    }
    Ok(())
}
