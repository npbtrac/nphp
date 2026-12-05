//! The XML serialization algorithm of the DOM Parsing spec, as php-src's
//! `xml_serializer.c` implements it (with the spec fixes it notes), for
//! the modern `Dom\` documents' `saveXml()`, `innerHTML` and
//! `outerHTML` of XML documents.
//!
//! The markup goes through a libxml2 output buffer with the document's
//! encoding; the XML declaration and the DTD nodes go through a libxml2
//! save context writing to the same bytes, as php-src does.

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void};
use std::rc::Rc;

use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlAttr, xmlDoc, xmlNode};

use crate::dom_object::{XML_NAMESPACE_URI, XMLNS_NAMESPACE_URI, make_c_text, read_text};
use crate::namespace_map::{XHTML_NAMESPACE_URI, has_namespace_uri};

unsafe extern "C" {
    fn xmlOutputBufferWrite(
        output_buffer: *mut libxml2_sys::xmlOutputBuffer,
        written_length: c_int,
        written_bytes: *const c_char,
    ) -> c_int;
}

/// How deep the serializer goes before giving up like php-src's stack
/// limit check.
const MAX_SERIALIZE_DEPTH: usize = 8192;

const HTML_VOID_NAME_ITEMS: &[&[u8]] = &[
    b"area",
    b"base",
    b"basefont",
    b"bgsound",
    b"br",
    b"col",
    b"embed",
    b"frame",
    b"hr",
    b"img",
    b"input",
    b"keygen",
    b"link",
    b"menuitem",
    b"meta",
    b"param",
    b"source",
    b"track",
    b"wbr",
];

/// Why serializing stopped.
pub(crate) enum SerializeFailure {
    /// libxml2 or the well-formed checks failed.
    Failed,
    /// The tree is too deep ("Maximum call stack size reached").
    TooDeep,
}

/// The namespace prefix map: a namespace's candidate prefixes, copied on
/// write as php-src shares it between an element and its children.
type PrefixMap = Rc<HashMap<Vec<u8>, Vec<Vec<u8>>>>;

/// The local prefixes map: the first namespace each prefix got.
#[derive(Default)]
struct LocalPrefixMap {
    entry_items: Vec<(Vec<u8>, Vec<u8>)>,
}

impl LocalPrefixMap {
    fn find_namespace(&self, prefix_bytes: &[u8]) -> Option<&[u8]> {
        self.entry_items
            .iter()
            .find(|(entry_prefix, _)| entry_prefix == prefix_bytes)
            .map(|(_, entry_namespace)| entry_namespace.as_slice())
    }

    fn add_entry(&mut self, prefix_bytes: &[u8], namespace_bytes: &[u8]) {
        if self.find_namespace(prefix_bytes).is_none() {
            self.entry_items
                .push((prefix_bytes.to_vec(), namespace_bytes.to_vec()));
        }
    }

    fn is_conflicting(&self, prefix_bytes: &[u8], namespace_bytes: &[u8]) -> bool {
        match self.find_namespace(prefix_bytes) {
            Some(found_namespace) => found_namespace != namespace_bytes,
            None => false,
        }
    }
}

fn add_prefix_entry(prefix_map: &mut PrefixMap, prefix_bytes: &[u8], namespace_bytes: &[u8]) {
    Rc::make_mut(prefix_map)
        .entry(namespace_bytes.to_vec())
        .or_default()
        .push(prefix_bytes.to_vec());
}

fn is_prefix_found(prefix_map: &PrefixMap, prefix_bytes: &[u8], namespace_bytes: &[u8]) -> bool {
    prefix_map
        .get(namespace_bytes)
        .is_some_and(|candidate_items| {
            candidate_items
                .iter()
                .any(|candidate_prefix| candidate_prefix == prefix_bytes)
        })
}

/// The output: markup through the encoding buffer, libxml2's own output
/// through the save context, both into `output_bytes`.
struct SerializeOutput {
    output_buffer: *mut libxml2_sys::xmlOutputBuffer,
    save_context: *mut libxml2_sys::xmlSaveCtxt,
    pending_bytes: Vec<u8>,
    is_failed: bool,
}

impl SerializeOutput {
    fn write_bytes(&mut self, written_bytes: &[u8]) {
        self.pending_bytes.extend_from_slice(written_bytes);
        if self.pending_bytes.len() >= 4096 {
            self.flush_pending();
        }
    }

    fn flush_pending(&mut self) {
        let mut written_offset = 0;
        while written_offset < self.pending_bytes.len() {
            let chunk_length = (self.pending_bytes.len() - written_offset).min(1 << 30);
            // SAFETY: a live output buffer and readable bytes.
            let write_status = unsafe {
                xmlOutputBufferWrite(
                    self.output_buffer,
                    chunk_length as c_int,
                    self.pending_bytes[written_offset..].as_ptr().cast(),
                )
            };
            if write_status < 0 {
                self.is_failed = true;
            }
            written_offset += chunk_length;
        }
        self.pending_bytes.clear();
    }

    /// Flushes the markup so far, before libxml2's save context writes.
    fn flush_markup(&mut self) {
        self.flush_pending();
        // SAFETY: a live output buffer.
        if unsafe { libxml2_sys::xmlOutputBufferFlush(self.output_buffer) } < 0 {
            self.is_failed = true;
        }
    }

    /// php-src's `dom_xml_common_text_serialization()`.
    fn write_escaped(&mut self, text_bytes: &[u8], is_attribute_mode: bool) {
        let mut last_offset = 0;
        for (byte_offset, text_byte) in text_bytes.iter().enumerate() {
            let replacement_bytes: &[u8] = match text_byte {
                b'&' => b"&amp;",
                b'<' => b"&lt;",
                b'>' => b"&gt;",
                b'"' if is_attribute_mode => b"&quot;",
                b'\t' if is_attribute_mode => b"&#9;",
                b'\n' if is_attribute_mode => b"&#10;",
                b'\r' if is_attribute_mode => b"&#13;",
                _ => continue,
            };
            self.pending_bytes
                .extend_from_slice(&text_bytes[last_offset..byte_offset]);
            self.pending_bytes.extend_from_slice(replacement_bytes);
            last_offset = byte_offset + 1;
        }
        self.write_bytes(&text_bytes[last_offset..]);
    }

    fn write_qualified(&mut self, prefix_bytes: Option<&[u8]>, name_bytes: &[u8]) {
        if let Some(prefix_bytes) = prefix_bytes {
            self.write_bytes(prefix_bytes);
            self.write_bytes(b":");
        }
        self.write_bytes(name_bytes);
    }
}

/// The libxml2 strings of an attribute's value ("" for none), as
/// php-src's `dom_get_attribute_value()` reads it: its first child's.
fn read_attribute_value<'text>(attribute_pointer: *const xmlAttr) -> &'text [u8] {
    // SAFETY: a live attribute.
    unsafe {
        let first_child = (*attribute_pointer).children;
        if first_child.is_null() {
            return b"";
        }
        read_text((*first_child).content)
    }
}

fn read_namespace_href<'text>(node_pointer: *const xmlNode) -> Option<&'text [u8]> {
    // SAFETY: a live node and its namespace.
    unsafe {
        let namespace_pointer = (*node_pointer).ns;
        if namespace_pointer.is_null() || (*namespace_pointer).href.is_null() {
            None
        } else {
            Some(read_text((*namespace_pointer).href))
        }
    }
}

fn read_namespace_prefix<'text>(node_pointer: *const xmlNode) -> Option<&'text [u8]> {
    // SAFETY: a live node and its namespace.
    unsafe {
        let namespace_pointer = (*node_pointer).ns;
        if namespace_pointer.is_null() || (*namespace_pointer).prefix.is_null() {
            None
        } else {
            Some(read_text((*namespace_pointer).prefix))
        }
    }
}

/// php-src's `dom_xml_str_equals_treat_nulls_as_empty()`.
fn is_equal_as_empty(first_bytes: Option<&[u8]>, second_bytes: Option<&[u8]>) -> bool {
    first_bytes.unwrap_or_default() == second_bytes.unwrap_or_default()
}

/// php-src's `dom_xml_check_char_production()`.
fn matches_char_production(text_bytes: &[u8]) -> bool {
    let Ok(text_str) = std::str::from_utf8(text_bytes) else {
        return false;
    };
    text_str.chars().all(|text_char| {
        let code_point = text_char as u32;
        matches!(code_point, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF)
    })
}

fn is_valid_ncname(name_bytes: &[u8]) -> bool {
    let name_c = make_c_text(name_bytes);
    // SAFETY: a NUL-terminated string.
    unsafe { libxml2_sys::xmlValidateNCName(name_c.as_ptr().cast(), 0) == 0 }
}

struct XmlSerializer {
    serialize_output: SerializeOutput,
    prefix_index: u32,
    require_well_formed: bool,
    current_depth: usize,
    failure_kind: Option<SerializeFailure>,
}

type StepResult = Result<(), ()>;

impl XmlSerializer {
    fn fail_step(&mut self) -> StepResult {
        if self.failure_kind.is_none() {
            self.failure_kind = Some(SerializeFailure::Failed);
        }
        Err(())
    }

    /// php-src's `dom_recording_the_namespace_information()`.
    fn record_namespace_information(
        prefix_map: &mut PrefixMap,
        local_prefixes: &mut LocalPrefixMap,
        element_node: *mut xmlNode,
    ) -> Option<Vec<u8>> {
        let mut default_namespace_value = None;
        // SAFETY: a live element's attributes.
        let mut attribute_pointer = unsafe { (*element_node).properties };
        while !attribute_pointer.is_null() {
            let attribute_node = attribute_pointer.cast::<xmlNode>();
            if has_namespace_uri(attribute_node, XMLNS_NAMESPACE_URI) {
                if read_namespace_prefix(attribute_node).is_none() {
                    default_namespace_value =
                        Some(read_attribute_value(attribute_pointer).to_vec());
                } else {
                    // SAFETY: a live attribute.
                    let prefix_definition = read_text(unsafe { (*attribute_pointer).name });
                    let namespace_definition = read_attribute_value(attribute_pointer);
                    if namespace_definition != XML_NAMESPACE_URI
                        && !is_prefix_found(prefix_map, prefix_definition, namespace_definition)
                    {
                        add_prefix_entry(prefix_map, prefix_definition, namespace_definition);
                        local_prefixes.add_entry(prefix_definition, namespace_definition);
                    }
                }
            }
            // SAFETY: as above.
            attribute_pointer = unsafe { (*attribute_pointer).next };
        }
        default_namespace_value
    }

    /// php-src's `dom_retrieve_a_preferred_prefix_string()`.
    fn retrieve_preferred_prefix(
        prefix_map: &PrefixMap,
        local_prefixes: &LocalPrefixMap,
        preferred_prefix: Option<&[u8]>,
        namespace_bytes: &[u8],
    ) -> Option<Vec<u8>> {
        let candidate_items = prefix_map.get(namespace_bytes)?;
        let mut last_non_conflicting = None;
        for candidate_prefix in candidate_items.iter().rev() {
            if !local_prefixes.is_conflicting(candidate_prefix, namespace_bytes) {
                if is_equal_as_empty(preferred_prefix, Some(candidate_prefix)) {
                    return Some(candidate_prefix.clone());
                }
                if last_non_conflicting.is_none() {
                    last_non_conflicting = Some(candidate_prefix.clone());
                }
            }
        }
        last_non_conflicting
    }

    /// php-src's `dom_xml_generate_a_prefix()`.
    fn generate_prefix(
        &mut self,
        prefix_map: &mut PrefixMap,
        local_prefixes: &mut LocalPrefixMap,
        namespace_bytes: &[u8],
    ) -> Vec<u8> {
        let generated_prefix = loop {
            let candidate_prefix = format!("ns{}", self.prefix_index).into_bytes();
            self.prefix_index = self.prefix_index.wrapping_add(1);
            if local_prefixes.find_namespace(&candidate_prefix).is_none() {
                break candidate_prefix;
            }
        };
        add_prefix_entry(prefix_map, &generated_prefix, namespace_bytes);
        local_prefixes.add_entry(&generated_prefix, namespace_bytes);
        generated_prefix
    }

    fn write_attribute_value(&mut self, attribute_pointer: *mut xmlAttr) {
        let serialize_output = &mut self.serialize_output;
        // SAFETY: a live attribute and its children.
        unsafe {
            serialize_output.write_bytes(read_text((*attribute_pointer).name));
            serialize_output.write_bytes(b"=\"");
            let mut child_node = (*attribute_pointer).children;
            while !child_node.is_null() {
                if (*child_node).type_ == libxml2_sys::XML_TEXT_NODE {
                    serialize_output.write_escaped(read_text((*child_node).content), true);
                } else if (*child_node).type_ == libxml2_sys::XML_ENTITY_REF_NODE {
                    serialize_output.write_bytes(b"&");
                    serialize_output.write_escaped(read_text((*child_node).name), true);
                    serialize_output.write_bytes(b";");
                }
                child_node = (*child_node).next;
            }
        }
        serialize_output.write_bytes(b"\"");
    }

    /// php-src's `dom_xml_serialize_attributes()`.
    fn serialize_attributes(
        &mut self,
        element_node: *mut xmlNode,
        prefix_map: &mut PrefixMap,
        local_prefixes: &mut LocalPrefixMap,
        ignores_namespace_definition: bool,
    ) -> StepResult {
        let mut localname_set: Vec<(Option<Vec<u8>>, Vec<u8>)> = Vec::new();
        // SAFETY: a live element's attributes.
        let mut attribute_pointer = unsafe { (*element_node).properties };
        while !attribute_pointer.is_null() {
            let attribute_node = attribute_pointer.cast::<xmlNode>();
            // SAFETY: a live attribute.
            let attribute_name = read_text(unsafe { (*attribute_pointer).name });
            let attribute_namespace = read_namespace_href(attribute_node);
            let attribute_prefix = read_namespace_prefix(attribute_node);
            // SAFETY: as above.
            let next_attribute = unsafe { (*attribute_pointer).next };
            if self.require_well_formed {
                let localname_key = (
                    attribute_namespace.map(<[u8]>::to_vec),
                    attribute_name.to_vec(),
                );
                if localname_set.contains(&localname_key) {
                    return self.fail_step();
                }
                localname_set.push(localname_key);
            }
            let mut candidate_prefix: Option<Vec<u8>> = None;
            if let Some(attribute_namespace) = attribute_namespace {
                candidate_prefix = Self::retrieve_preferred_prefix(
                    prefix_map,
                    local_prefixes,
                    attribute_prefix,
                    attribute_namespace,
                );
                if has_namespace_uri(attribute_node, XMLNS_NAMESPACE_URI) {
                    let attribute_value = read_attribute_value(attribute_pointer);
                    if attribute_value == XML_NAMESPACE_URI {
                        attribute_pointer = next_attribute;
                        continue;
                    }
                    if ignores_namespace_definition
                        && attribute_prefix.is_none()
                        && !is_equal_as_empty(
                            read_namespace_href(element_node),
                            Some(attribute_value),
                        )
                    {
                        attribute_pointer = next_attribute;
                        continue;
                    }
                    if attribute_prefix.is_some() {
                        let local_value = local_prefixes.find_namespace(attribute_name);
                        if local_value != Some(attribute_value)
                            && is_prefix_found(prefix_map, attribute_name, attribute_value)
                        {
                            attribute_pointer = next_attribute;
                            continue;
                        }
                    }
                    if attribute_prefix == Some(b"xmlns".as_slice()) {
                        candidate_prefix = Some(b"xmlns".to_vec());
                    }
                    if self.require_well_formed
                        && (attribute_value == XMLNS_NAMESPACE_URI
                            || (attribute_value.is_empty() && candidate_prefix.is_some()))
                    {
                        return self.fail_step();
                    }
                } else if candidate_prefix.is_none() {
                    let new_prefix = match attribute_prefix {
                        Some(attribute_prefix)
                            if local_prefixes.find_namespace(attribute_prefix).is_none() =>
                        {
                            add_prefix_entry(prefix_map, attribute_prefix, attribute_namespace);
                            local_prefixes.add_entry(attribute_prefix, attribute_namespace);
                            attribute_prefix.to_vec()
                        }
                        _ => self.generate_prefix(prefix_map, local_prefixes, attribute_namespace),
                    };
                    let serialize_output = &mut self.serialize_output;
                    serialize_output.write_bytes(b" xmlns:");
                    serialize_output.write_bytes(&new_prefix);
                    serialize_output.write_bytes(b"=\"");
                    serialize_output.write_escaped(attribute_namespace, true);
                    serialize_output.write_bytes(b"\"");
                    candidate_prefix = Some(new_prefix);
                }
            }
            self.serialize_output.write_bytes(b" ");
            if let Some(candidate_prefix) = &candidate_prefix {
                self.serialize_output.write_bytes(candidate_prefix);
                self.serialize_output.write_bytes(b":");
            }
            if self.require_well_formed
                && (!is_valid_ncname(attribute_name)
                    || (attribute_name == b"xmlns" && attribute_namespace.is_none()))
            {
                return self.fail_step();
            }
            self.write_attribute_value(attribute_pointer);
            attribute_pointer = next_attribute;
        }
        Ok(())
    }

    /// php-src's `dom_xml_serialize_element_node()`.
    fn serialize_element(
        &mut self,
        context_namespace: Option<&[u8]>,
        parent_map: &PrefixMap,
        element_node: *mut xmlNode,
        mut indent_level: i32,
    ) -> StepResult {
        // SAFETY: a live element.
        let (element_name, first_child) =
            unsafe { (read_text((*element_node).name), (*element_node).children) };
        if self.require_well_formed && !is_valid_ncname(element_name) {
            return self.fail_step();
        }
        let should_format =
            indent_level >= 0 && !first_child.is_null() && should_format_element(element_node);
        self.serialize_output.write_bytes(b"<");
        let mut qualified_prefix: Option<Vec<u8>> = None;
        let mut ignores_namespace_definition = false;
        let mut prefix_map = parent_map.clone();
        let mut local_prefixes = LocalPrefixMap::default();
        let local_default_namespace =
            Self::record_namespace_information(&mut prefix_map, &mut local_prefixes, element_node);
        let mut inherited_namespace: Option<Vec<u8>> = context_namespace.map(<[u8]>::to_vec);
        let element_namespace = read_namespace_href(element_node);
        if inherited_namespace.as_deref() == element_namespace {
            if local_default_namespace.is_some() {
                ignores_namespace_definition = true;
            }
            if has_namespace_uri(element_node, XML_NAMESPACE_URI) {
                qualified_prefix = Some(b"xml".to_vec());
            }
            self.serialize_output
                .write_qualified(qualified_prefix.as_deref(), element_name);
        } else {
            let mut element_prefix = read_namespace_prefix(element_node).map(<[u8]>::to_vec);
            let mut candidate_prefix = if element_prefix.is_none()
                && is_equal_as_empty(element_namespace, local_default_namespace.as_deref())
            {
                None
            } else {
                Self::retrieve_preferred_prefix(
                    &prefix_map,
                    &local_prefixes,
                    element_prefix.as_deref(),
                    element_namespace.unwrap_or_default(),
                )
            };
            if element_prefix.as_deref() == Some(b"xmlns".as_slice()) {
                if self.require_well_formed {
                    return self.fail_step();
                }
                candidate_prefix = element_prefix.clone();
            }
            let set_inherited_from_local = |inherited_namespace: &mut Option<Vec<u8>>| {
                if let Some(local_default_namespace) = &local_default_namespace {
                    *inherited_namespace = if local_default_namespace.is_empty() {
                        None
                    } else {
                        Some(local_default_namespace.clone())
                    };
                }
            };
            if let Some(candidate_prefix) = candidate_prefix {
                qualified_prefix = Some(candidate_prefix);
                if local_default_namespace
                    .as_deref()
                    .is_some_and(|local_default| local_default != XML_NAMESPACE_URI)
                {
                    set_inherited_from_local(&mut inherited_namespace);
                }
                self.serialize_output
                    .write_qualified(qualified_prefix.as_deref(), element_name);
            } else if let Some(prefix_bytes) = element_prefix.take() {
                let namespace_bytes = element_namespace.unwrap_or_default();
                let used_prefix = if local_prefixes.find_namespace(&prefix_bytes).is_some() {
                    self.generate_prefix(&mut prefix_map, &mut local_prefixes, namespace_bytes)
                } else {
                    add_prefix_entry(&mut prefix_map, &prefix_bytes, namespace_bytes);
                    local_prefixes.add_entry(&prefix_bytes, namespace_bytes);
                    prefix_bytes
                };
                let serialize_output = &mut self.serialize_output;
                serialize_output.write_qualified(Some(&used_prefix), element_name);
                serialize_output.write_bytes(b" xmlns:");
                serialize_output.write_bytes(&used_prefix);
                serialize_output.write_bytes(b"=\"");
                serialize_output.write_escaped(namespace_bytes, true);
                serialize_output.write_bytes(b"\"");
                qualified_prefix = Some(used_prefix);
                set_inherited_from_local(&mut inherited_namespace);
            } else if local_default_namespace.is_none()
                || !is_equal_as_empty(local_default_namespace.as_deref(), element_namespace)
            {
                ignores_namespace_definition = true;
                inherited_namespace = element_namespace.map(<[u8]>::to_vec);
                let serialize_output = &mut self.serialize_output;
                serialize_output.write_bytes(element_name);
                serialize_output.write_bytes(b" xmlns=\"");
                serialize_output.write_escaped(element_namespace.unwrap_or_default(), true);
                serialize_output.write_bytes(b"\"");
            } else {
                inherited_namespace = element_namespace.map(<[u8]>::to_vec);
                self.serialize_output.write_bytes(element_name);
            }
        }
        self.serialize_attributes(
            element_node,
            &mut prefix_map,
            &mut local_prefixes,
            ignores_namespace_definition,
        )?;
        let mut skips_end_tag = false;
        if first_child.is_null() {
            // SAFETY: reading the thread's libxml2 setting, restored.
            let no_empty_tags = unsafe {
                let old_setting = libxml2_sys::nphp_set_save_no_empty_tags(0);
                libxml2_sys::nphp_set_save_no_empty_tags(old_setting);
                old_setting != 0
            };
            if no_empty_tags {
                // `<x></x>`.
            } else if has_namespace_uri(element_node, XHTML_NAMESPACE_URI) {
                if HTML_VOID_NAME_ITEMS.contains(&element_name) {
                    self.serialize_output.write_bytes(b" /");
                    skips_end_tag = true;
                }
            } else {
                self.serialize_output.write_bytes(b"/");
                skips_end_tag = true;
            }
        }
        self.serialize_output.write_bytes(b">");
        if !skips_end_tag {
            if should_format {
                indent_level += 1;
            } else {
                indent_level = -1;
            }
            let mut child_node = first_child;
            while !child_node.is_null() {
                if should_format {
                    self.write_indents(indent_level);
                }
                self.serialize_node(
                    &prefix_map,
                    child_node,
                    inherited_namespace.as_deref(),
                    indent_level,
                )?;
                // SAFETY: a live child.
                child_node = unsafe { (*child_node).next };
            }
            if should_format {
                indent_level -= 1;
                self.write_indents(indent_level);
            }
            let serialize_output = &mut self.serialize_output;
            serialize_output.write_bytes(b"</");
            serialize_output.write_qualified(qualified_prefix.as_deref(), element_name);
            serialize_output.write_bytes(b">");
        }
        Ok(())
    }

    fn write_indents(&mut self, indent_level: i32) {
        self.serialize_output.write_bytes(b"\n");
        for _ in 0..indent_level.max(0) {
            self.serialize_output.write_bytes(b"  ");
        }
    }

    /// php-src's `dom_xml_serializing_a_document_node()`.
    fn serialize_document(
        &mut self,
        prefix_map: &PrefixMap,
        document_node: *mut xmlNode,
        context_namespace: Option<&[u8]>,
        indent_level: i32,
    ) -> StepResult {
        self.serialize_output.flush_markup();
        // SAFETY: a shallow copy of a live document without children, as
        // php-src makes for the XML declaration.
        unsafe {
            let mut declaration_document: xmlDoc = std::ptr::read(document_node.cast::<xmlDoc>());
            declaration_document.children = std::ptr::null_mut();
            declaration_document.last = std::ptr::null_mut();
            let save_context = self.serialize_output.save_context;
            if libxml2_sys::xmlSaveDoc(save_context, &mut declaration_document) < 0
                || libxml2_sys::xmlSaveFlush(save_context) < 0
            {
                return self.fail_step();
            }
        }
        // SAFETY: a live document's children.
        let mut child_node = unsafe { (*document_node).children };
        while !child_node.is_null() {
            self.serialize_node(prefix_map, child_node, context_namespace, indent_level)?;
            // SAFETY: as above.
            child_node = unsafe { (*child_node).next };
        }
        Ok(())
    }

    /// php-src's `dom_xml_serialization_algorithm()`.
    fn serialize_node(
        &mut self,
        prefix_map: &PrefixMap,
        node_pointer: *mut xmlNode,
        context_namespace: Option<&[u8]>,
        indent_level: i32,
    ) -> StepResult {
        if self.current_depth >= MAX_SERIALIZE_DEPTH {
            self.failure_kind = Some(SerializeFailure::TooDeep);
            return Err(());
        }
        self.current_depth += 1;
        let step_result =
            self.serialize_node_inner(prefix_map, node_pointer, context_namespace, indent_level);
        self.current_depth -= 1;
        step_result
    }

    fn serialize_node_inner(
        &mut self,
        prefix_map: &PrefixMap,
        node_pointer: *mut xmlNode,
        context_namespace: Option<&[u8]>,
        indent_level: i32,
    ) -> StepResult {
        // SAFETY: a live node.
        let (node_type, node_content, node_name) = unsafe {
            (
                (*node_pointer).type_,
                (*node_pointer).content,
                (*node_pointer).name,
            )
        };
        match node_type {
            libxml2_sys::XML_ELEMENT_NODE => {
                self.serialize_element(context_namespace, prefix_map, node_pointer, indent_level)
            }
            libxml2_sys::XML_DOCUMENT_FRAG_NODE => {
                // SAFETY: a live fragment's children.
                let mut child_node = unsafe { (*node_pointer).children };
                while !child_node.is_null() {
                    self.serialize_node(prefix_map, child_node, context_namespace, indent_level)?;
                    // SAFETY: as above.
                    child_node = unsafe { (*child_node).next };
                }
                Ok(())
            }
            libxml2_sys::XML_DOCUMENT_NODE | libxml2_sys::XML_HTML_DOCUMENT_NODE => {
                self.serialize_document(prefix_map, node_pointer, context_namespace, indent_level)
            }
            libxml2_sys::XML_TEXT_NODE => {
                let content_bytes = read_text(node_content);
                if self.require_well_formed
                    && !node_content.is_null()
                    && !matches_char_production(content_bytes)
                {
                    return self.fail_step();
                }
                self.serialize_output.write_escaped(content_bytes, false);
                Ok(())
            }
            libxml2_sys::XML_COMMENT_NODE => {
                let content_bytes = read_text(node_content);
                if self.require_well_formed
                    && (!matches_char_production(content_bytes)
                        || content_bytes.windows(2).any(|byte_pair| byte_pair == b"--")
                        || content_bytes.last() == Some(&b'-'))
                {
                    return self.fail_step();
                }
                let serialize_output = &mut self.serialize_output;
                serialize_output.write_bytes(b"<!--");
                serialize_output.write_bytes(content_bytes);
                serialize_output.write_bytes(b"-->");
                Ok(())
            }
            libxml2_sys::XML_PI_NODE => {
                let target_bytes = read_text(node_name);
                let content_bytes = read_text(node_content);
                if self.require_well_formed
                    && (target_bytes.contains(&b':')
                        || target_bytes.eq_ignore_ascii_case(b"xml")
                        || !matches_char_production(content_bytes)
                        || content_bytes.windows(2).any(|byte_pair| byte_pair == b"?>"))
                {
                    return self.fail_step();
                }
                let serialize_output = &mut self.serialize_output;
                serialize_output.write_bytes(b"<?");
                serialize_output.write_bytes(target_bytes);
                serialize_output.write_bytes(b" ");
                serialize_output.write_bytes(content_bytes);
                serialize_output.write_bytes(b"?>");
                Ok(())
            }
            libxml2_sys::XML_CDATA_SECTION_NODE => {
                let serialize_output = &mut self.serialize_output;
                serialize_output.write_bytes(b"<![CDATA[");
                serialize_output.write_bytes(read_text(node_content));
                serialize_output.write_bytes(b"]]>");
                Ok(())
            }
            libxml2_sys::XML_ATTRIBUTE_NODE => {
                if let Some(attribute_prefix) = read_namespace_prefix(node_pointer) {
                    self.serialize_output.write_bytes(attribute_prefix);
                    self.serialize_output.write_bytes(b":");
                }
                self.write_attribute_value(node_pointer.cast());
                Ok(())
            }
            _ => {
                self.serialize_output.flush_markup();
                let save_context = self.serialize_output.save_context;
                // SAFETY: a live node and save context.
                unsafe {
                    if libxml2_sys::xmlSaveTree(save_context, node_pointer) < 0
                        || libxml2_sys::xmlSaveFlush(save_context) < 0
                    {
                        return self.fail_step();
                    }
                }
                if node_type == libxml2_sys::XML_DTD_NODE {
                    self.serialize_output.write_bytes(b"\n");
                }
                Ok(())
            }
        }
    }
}

/// php-src's `dom_xml_should_format_element()`.
fn should_format_element(element_node: *mut xmlNode) -> bool {
    // SAFETY: a live element's children.
    unsafe {
        let mut child_node = (*element_node).children;
        while !child_node.is_null() {
            let child_type = (*child_node).type_;
            if child_type == libxml2_sys::XML_TEXT_NODE
                || child_type == libxml2_sys::XML_ENTITY_REF_NODE
                || child_type == libxml2_sys::XML_CDATA_SECTION_NODE
            {
                return false;
            }
            child_node = (*child_node).next;
        }
    }
    true
}

/// php-src's `php_new_dom_dump_node_to_str_ex()` and `dom_xml_serialize()`:
/// the markup of a node in `encoding_name` (UTF-8 when NULL).
pub(crate) fn serialize_xml_node(
    node_pointer: *mut xmlNode,
    save_options: c_int,
    is_formatted: bool,
    require_well_formed: bool,
    encoding_name: *const u8,
) -> Result<Vec<u8>, SerializeFailure> {
    let mut output_bytes: Box<Vec<u8>> = Box::default();
    let output_context = (&mut *output_bytes as *mut Vec<u8>).cast::<c_void>();
    let encoding_pointer: *const c_char = if encoding_name.is_null() {
        c"UTF-8".as_ptr()
    } else {
        encoding_name.cast()
    };
    // SAFETY: plain libxml2 calls; the bytes outlive both writers.
    unsafe {
        let save_context = libxml2_sys::xmlSaveToIO(
            Some(nphp_ext_libxml::append_output_bytes),
            None,
            output_context,
            encoding_pointer,
            libxml2_sys::XML_SAVE_AS_XML | save_options,
        );
        if save_context.is_null() {
            return Err(SerializeFailure::Failed);
        }
        let encoding_handler = libxml2_sys::xmlFindCharEncodingHandler(encoding_pointer);
        let output_buffer = libxml2_sys::xmlOutputBufferCreateIO(
            Some(nphp_ext_libxml::append_output_bytes),
            None,
            output_context,
            encoding_handler,
        );
        if output_buffer.is_null() {
            if !encoding_handler.is_null() {
                libxml2_sys::xmlCharEncCloseFunc(encoding_handler);
            }
            libxml2_sys::xmlSaveClose(save_context);
            return Err(SerializeFailure::Failed);
        }
        let mut xml_serializer = XmlSerializer {
            serialize_output: SerializeOutput {
                output_buffer,
                save_context,
                pending_bytes: Vec::new(),
                is_failed: false,
            },
            prefix_index: 1,
            require_well_formed,
            current_depth: 0,
            failure_kind: None,
        };
        let mut prefix_map: PrefixMap = Rc::default();
        add_prefix_entry(&mut prefix_map, b"xml", XML_NAMESPACE_URI);
        let indent_level = if is_formatted { 0 } else { -1 };
        let step_result =
            xml_serializer.serialize_node(&prefix_map, node_pointer, None, indent_level);
        xml_serializer.serialize_output.flush_markup();
        let mut close_status = libxml2_sys::xmlOutputBufferClose(output_buffer);
        close_status |= libxml2_sys::xmlSaveClose(save_context);
        if step_result.is_err() {
            return Err(xml_serializer
                .failure_kind
                .unwrap_or(SerializeFailure::Failed));
        }
        if close_status < 0 || xml_serializer.serialize_output.is_failed {
            return Err(SerializeFailure::Failed);
        }
    }
    Ok(*output_bytes)
}
