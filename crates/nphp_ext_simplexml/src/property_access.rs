//! SimpleXML's object handlers, ported from php-src's `simplexml.c`:
//! properties are child elements (`$x->a`), dimensions are attributes
//! (`$x['id']`) or the n-th of a list of elements (`$x->a[1]`), and the
//! properties `var_export()`, `(array)` and `json_encode()` see are built
//! from the tree (`sxe_get_prop_hash()`).

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativePropertyHandler,
    NativeResult, ObjectHandle, PhpArray, PhpString, PhpValue, PropertyCheckKind,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::xmlNode;

use crate::sxe_object::{
    IterState, IterType, SxeObject, create_child_value, cut_c_name, fetch_iter_node,
    invalidate_list_cache, is_name_equal, match_namespace, read_attribute_list, read_list_text,
    read_node_text, reset_iter_node,
};

/// The handlers the engine calls for every SimpleXML object.
pub(crate) static SXE_PROPERTY_HANDLER: NativePropertyHandler = NativePropertyHandler {
    read_property: read_element_property,
    write_property: write_element_property,
    has_property: check_element_property,
    unset_property: unset_element_property,
    collect_debug_items: |_, _| None,
    read_dimension: Some(read_element_dimension),
    replaces_shown_properties: false,
    read_quiet_property: Some(read_quiet_property),
    fetch_property_pointer: Some(fetch_property_pointer),
    fetch_write_dimension: Some(fetch_write_dimension),
    write_dimension: Some(write_element_dimension),
    has_dimension: Some(check_element_dimension),
    unset_dimension: Some(unset_element_dimension),
    collect_property_items: Some(collect_element_properties),
};

/// Whether an access is to elements or attributes (php-src's
/// `sxe_access_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AccessMode {
    Elements,
    Attributes,
}

/// php-src's `type` argument of `read_property`/`read_dimension`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadKind {
    Read,
    /// `BP_VAR_IS`.
    Quiet,
    /// `BP_VAR_W`: a missing n-th element is created.
    Write,
}

/// The member an access names.
#[derive(Debug, Clone, PartialEq, Eq)]
enum MemberKey {
    /// `$x[] = ...`.
    Missing,
    Offset(i64),
    Name(Vec<u8>),
}

impl MemberKey {
    fn read_offset(&self) -> Option<i64> {
        match self {
            MemberKey::Offset(member_offset) => Some(*member_offset),
            _ => None,
        }
    }

    fn is_offset_or_missing(&self) -> bool {
        !matches!(self, MemberKey::Name(_))
    }
}

/// A member as php-src reads it: an int stays an offset, anything else
/// is a name (`zval_try_get_string_func()`).
fn read_member_key(
    native_context: &mut dyn NativeContext,
    member_value: Option<&PhpValue>,
) -> Result<MemberKey, NativeError> {
    let Some(member_value) = member_value else {
        return Ok(MemberKey::Missing);
    };
    Ok(match member_value.resolve_reference() {
        PhpValue::Int(member_offset) => MemberKey::Offset(member_offset),
        PhpValue::String(member_name) => MemberKey::Name(member_name.get_byte_slice().to_vec()),
        other_value => MemberKey::Name(
            native_context
                .convert_to_string(&other_value)?
                .get_byte_slice()
                .to_vec(),
        ),
    })
}

fn find_sxe(object_handle: &ObjectHandle) -> Option<SxeObject> {
    SxeObject::find_sxe_object(object_handle)
}

fn read_element_property(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
) -> Option<NativeResult> {
    let sxe_object = find_sxe(object_handle)?;
    Some(read_member(
        native_context,
        &sxe_object,
        MemberKey::Name(property_name.get_byte_slice().to_vec()),
        AccessMode::Elements,
        ReadKind::Read,
    ))
}

fn read_quiet_property(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
) -> Option<NativeResult> {
    let sxe_object = find_sxe(object_handle)?;
    Some(read_member(
        native_context,
        &sxe_object,
        MemberKey::Name(property_name.get_byte_slice().to_vec()),
        AccessMode::Elements,
        ReadKind::Quiet,
    ))
}

fn read_element_dimension(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    dimension_key: &PhpValue,
) -> Option<NativeResult> {
    let sxe_object = find_sxe(object_handle)?;
    Some(
        read_member_key(native_context, Some(dimension_key)).and_then(|member_key| {
            read_member(
                native_context,
                &sxe_object,
                member_key,
                AccessMode::Attributes,
                ReadKind::Read,
            )
        }),
    )
}

fn fetch_write_dimension(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    dimension_key: Option<&PhpValue>,
) -> Option<NativeResult> {
    let sxe_object = find_sxe(object_handle)?;
    Some(
        read_member_key(native_context, dimension_key).and_then(|member_key| {
            read_member(
                native_context,
                &sxe_object,
                member_key,
                AccessMode::Attributes,
                ReadKind::Write,
            )
        }),
    )
}

/// php-src's `sxe_prop_dim_read()`.
fn read_member(
    native_context: &mut dyn NativeContext,
    sxe_object: &SxeObject,
    member_key: MemberKey,
    mut access_mode: AccessMode,
    read_kind: ReadKind,
) -> NativeResult {
    let sxe_payload = sxe_object.read_payload();
    let iter_state = sxe_payload.read_iter_state();
    match &member_key {
        MemberKey::Missing if iter_state.iter_type == IterType::AttributeList => {
            return Err(NativeError::create_throw(
                "Error",
                "Cannot create unnamed attribute",
            ));
        }
        MemberKey::Missing => access_mode = AccessMode::Elements,
        MemberKey::Offset(_) if iter_state.iter_type != IterType::AttributeList => {
            access_mode = AccessMode::Elements;
        }
        _ => {}
    }
    let own_node = sxe_payload.read_node()?;
    let mut current_node = own_node;
    let mut attribute_node: *mut xmlNode = std::ptr::null_mut();
    let mut has_name_test = false;
    // SAFETY: live nodes of the object's tree.
    unsafe {
        if iter_state.iter_type == IterType::AttributeList {
            access_mode = AccessMode::Attributes;
            current_node = sxe_payload.find_first_node();
            attribute_node = current_node;
            has_name_test = iter_state.iter_name.is_some();
        } else if iter_state.iter_type != IterType::ChildElement {
            current_node = sxe_payload.find_first_node();
            if !current_node.is_null() {
                attribute_node = read_attribute_list(current_node);
            }
            if member_key == MemberKey::Missing
                && !current_node.is_null()
                && !(*current_node).parent.is_null()
                && (*(*current_node).parent).type_ == libxml2_sys::XML_DOCUMENT_NODE
            {
                return Err(NativeError::create_throw(
                    "Error",
                    "Cannot create unnamed attribute",
                ));
            }
        }
        if current_node.is_null() {
            return Ok(PhpValue::Null);
        }
        let ns_prefix = iter_state.ns_prefix.as_deref();
        if access_mode == AccessMode::Attributes {
            let found_attribute =
                find_attribute(&iter_state, attribute_node, has_name_test, &member_key);
            if found_attribute.is_null() {
                return Ok(PhpValue::Null);
            }
            return create_child_value(
                native_context,
                sxe_object,
                found_attribute,
                IterType::NoIteration,
                None,
                ns_prefix,
                iter_state.is_prefix,
            );
        }
        if let MemberKey::Name(member_name) = &member_key {
            // In `BP_VAR_IS` mode only an element that exists.
            if read_kind != ReadKind::Quiet
                || !find_element_by_name(&iter_state, (*current_node).children, member_name)
                    .is_null()
            {
                return create_child_value(
                    native_context,
                    sxe_object,
                    current_node,
                    IterType::NamedElement,
                    Some(member_name),
                    ns_prefix,
                    iter_state.is_prefix,
                );
            }
            return Ok(PhpValue::Null);
        }
        let mut element_count = 0;
        let mut is_appendable = true;
        let list_node = current_node;
        let member_offset = member_key.read_offset();
        if iter_state.iter_type == IterType::ChildElement {
            current_node = sxe_payload.find_first_node();
        }
        if iter_state.iter_type == IterType::NoIteration {
            if member_offset.is_some_and(|member_offset| member_offset != 0) {
                current_node = std::ptr::null_mut();
                is_appendable = false;
            }
        } else if let Some(member_offset) = member_offset {
            current_node = find_element_by_offset(
                &iter_state,
                member_offset,
                current_node,
                &mut element_count,
            );
        } else {
            current_node = std::ptr::null_mut();
        }
        if !current_node.is_null() {
            return create_child_value(
                native_context,
                sxe_object,
                current_node,
                IterType::NoIteration,
                None,
                ns_prefix,
                iter_state.is_prefix,
            );
        }
        if read_kind != ReadKind::Write {
            return Ok(PhpValue::Null);
        }
        if let Some(member_offset) = member_offset
            && (member_offset < 0 || element_count < member_offset)
        {
            native_context.report_warning(&format!(
                "Cannot add element {} number {member_offset} when only {element_count} such elements exist",
                String::from_utf8_lossy(read_node_text((*list_node).name))
            ));
        }
        if is_appendable && member_offset.is_none_or(|member_offset| member_offset >= 0) {
            let new_node = libxml2_sys::xmlNewTextChild(
                (*list_node).parent,
                (*list_node).ns,
                (*list_node).name,
                std::ptr::null(),
            );
            return create_child_value(
                native_context,
                sxe_object,
                new_node,
                IterType::NoIteration,
                None,
                ns_prefix,
                iter_state.is_prefix,
            );
        }
    }
    Ok(PhpValue::Null)
}

/// The attribute a member names: by name, or the n-th (php-src's loops
/// over `attr` in `sxe_prop_dim_read()` and its siblings).
///
/// # Safety
/// `first_attribute` is null or a live attribute list.
unsafe fn find_attribute(
    iter_state: &IterState,
    first_attribute: *mut xmlNode,
    has_name_test: bool,
    member_key: &MemberKey,
) -> *mut xmlNode {
    let iter_name = iter_state.iter_name.as_deref().unwrap_or_default();
    let ns_prefix = iter_state.ns_prefix.as_deref();
    let mut attribute_node = first_attribute;
    let mut attribute_index = 0;
    // SAFETY: as the caller promises.
    unsafe {
        while !attribute_node.is_null() {
            let is_candidate = (!has_name_test || is_name_equal((*attribute_node).name, iter_name))
                && match_namespace(attribute_node, ns_prefix, iter_state.is_prefix);
            match member_key {
                MemberKey::Offset(member_offset) => {
                    if attribute_index > *member_offset {
                        break;
                    }
                    if is_candidate {
                        if attribute_index == *member_offset {
                            return attribute_node;
                        }
                        attribute_index += 1;
                    }
                }
                MemberKey::Name(member_name) => {
                    if is_candidate && is_name_equal((*attribute_node).name, member_name) {
                        return attribute_node;
                    }
                }
                MemberKey::Missing => break,
            }
            attribute_node = (*attribute_node).next;
        }
    }
    std::ptr::null_mut()
}

/// php-src's `sxe_get_element_by_offset()`; `element_count` gets how many
/// elements of the list were passed.
///
/// # Safety
/// `start_node` is null or a live node.
unsafe fn find_element_by_offset(
    iter_state: &IterState,
    member_offset: i64,
    start_node: *mut xmlNode,
    element_count: &mut i64,
) -> *mut xmlNode {
    if iter_state.iter_type == IterType::NoIteration {
        *element_count = 0;
        return if member_offset == 0 {
            start_node
        } else {
            std::ptr::null_mut()
        };
    }
    let mut current_node = start_node;
    let mut node_index = 0;
    // SAFETY: as the caller promises.
    unsafe {
        while !current_node.is_null() && (member_offset < 0 || node_index <= member_offset) {
            if (*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE
                && match_namespace(
                    current_node,
                    iter_state.ns_prefix.as_deref(),
                    iter_state.is_prefix,
                )
                && (iter_state.iter_type == IterType::ChildElement
                    || (iter_state.iter_type == IterType::NamedElement
                        && is_name_equal(
                            (*current_node).name,
                            iter_state.iter_name.as_deref().unwrap_or_default(),
                        )))
            {
                if node_index == member_offset {
                    break;
                }
                node_index += 1;
            }
            current_node = (*current_node).next;
        }
    }
    *element_count = node_index;
    current_node
}

/// php-src's `sxe_find_element_by_name()`.
///
/// # Safety
/// `start_node` is null or a live node.
unsafe fn find_element_by_name(
    iter_state: &IterState,
    start_node: *mut xmlNode,
    element_name: &[u8],
) -> *mut xmlNode {
    let mut current_node = start_node;
    // SAFETY: as the caller promises.
    unsafe {
        while !current_node.is_null() {
            if (*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE
                && match_namespace(
                    current_node,
                    iter_state.ns_prefix.as_deref(),
                    iter_state.is_prefix,
                )
                && is_name_equal((*current_node).name, element_name)
            {
                return current_node;
            }
            current_node = (*current_node).next;
        }
    }
    std::ptr::null_mut()
}

fn write_element_property(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
    new_value: PhpValue,
) -> Option<Result<(), NativeError>> {
    let sxe_object = find_sxe(object_handle)?;
    Some(
        write_member(
            native_context,
            &sxe_object,
            MemberKey::Name(property_name.get_byte_slice().to_vec()),
            false,
            Some(new_value),
            AccessMode::Elements,
        )
        .map(|_| ()),
    )
}

fn write_element_dimension(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    dimension_key: Option<&PhpValue>,
    new_value: PhpValue,
) -> Option<Result<(), NativeError>> {
    let sxe_object = find_sxe(object_handle)?;
    let is_converted = dimension_key.is_some_and(|dimension_key| {
        !matches!(
            dimension_key.resolve_reference(),
            PhpValue::Int(_) | PhpValue::String(_)
        )
    });
    Some(
        read_member_key(native_context, dimension_key).and_then(|member_key| {
            write_member(
                native_context,
                &sxe_object,
                member_key,
                is_converted,
                Some(new_value),
                AccessMode::Attributes,
            )
            .map(|_| ())
        }),
    )
}

/// php-src's `sxe_property_get_adr()`: a missing element is created, and
/// the write goes into an object of it.
fn fetch_property_pointer(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
) -> Option<NativeResult> {
    let sxe_object = find_sxe(object_handle)?;
    let sxe_payload = sxe_object.read_payload();
    let own_node = match sxe_payload.read_node() {
        Ok(own_node) => own_node,
        Err(native_error) => return Some(Err(native_error)),
    };
    let iter_state = sxe_payload.read_iter_state();
    let property_bytes = property_name.get_byte_slice();
    if !find_named_parent(sxe_payload, &iter_state, own_node, property_bytes).is_null() {
        return None;
    }
    let new_node = match write_member(
        native_context,
        &sxe_object,
        MemberKey::Name(property_bytes.to_vec()),
        false,
        None,
        AccessMode::Elements,
    ) {
        Ok(new_node) => new_node,
        Err(native_error) => return Some(Err(native_error)),
    };
    Some(
        create_child_value(
            native_context,
            &sxe_object,
            new_node,
            IterType::NoIteration,
            None,
            iter_state.ns_prefix.as_deref(),
            iter_state.is_prefix,
        )
        .inspect(|pointer_value| sxe_payload.set_pointer_value(pointer_value.clone())),
    )
}

/// php-src's `sxe_get_element_by_name()`: the node whose children hold an
/// element of that name, or null.
fn find_named_parent(
    sxe_payload: &crate::sxe_object::SxePayload,
    iter_state: &IterState,
    own_node: *mut xmlNode,
    element_name: &[u8],
) -> *mut xmlNode {
    let mut parent_node = own_node;
    let mut current_node = own_node;
    if iter_state.iter_type != IterType::AttributeList {
        let mut first_state = iter_state.clone();
        if first_state.iter_type == IterType::NoIteration {
            first_state.iter_type = IterType::ChildElement;
        }
        current_node = reset_iter_node(&first_state, sxe_payload.get_node());
    }
    // SAFETY: live nodes of the object's tree.
    unsafe {
        if iter_state.iter_type == IterType::NamedElement {
            parent_node = find_element_by_name(
                iter_state,
                current_node,
                iter_state.iter_name.as_deref().unwrap_or_default(),
            );
            if parent_node.is_null() {
                return std::ptr::null_mut();
            }
            current_node = (*parent_node).children;
        }
        while !current_node.is_null() {
            if (*current_node).type_ == libxml2_sys::XML_ELEMENT_NODE
                && match_namespace(
                    current_node,
                    iter_state.ns_prefix.as_deref(),
                    iter_state.is_prefix,
                )
                && is_name_equal((*current_node).name, element_name)
            {
                return parent_node;
            }
            current_node = (*current_node).next;
        }
    }
    std::ptr::null_mut()
}

/// The text a value is written as, or the `TypeError` of a complex value.
fn read_written_text(
    native_context: &mut dyn NativeContext,
    new_value: &PhpValue,
    access_mode: AccessMode,
) -> Result<Vec<u8>, NativeError> {
    match new_value.resolve_reference() {
        PhpValue::Object(object_handle)
            if object_handle
                .get_class_name()
                .get_byte_slice()
                .eq_ignore_ascii_case(b"SimpleXMLElement") =>
        {
            Ok(SxeObject::find_sxe_object(&object_handle)
                .and_then(|value_sxe| value_sxe.read_payload().read_cast_text())
                .unwrap_or_default())
        }
        PhpValue::Object(_) | PhpValue::Array(_) | PhpValue::Resource(_) => {
            let type_name = match new_value.resolve_reference() {
                PhpValue::Object(object_handle) => object_handle.get_display_class_name(),
                PhpValue::Array(_) => "array".to_string(),
                _ => "resource".to_string(),
            };
            Err(NativeError::create_type_error(format!(
                "It's not possible to assign a complex type to {}, {type_name} given",
                if access_mode == AccessMode::Attributes {
                    "attributes"
                } else {
                    "properties"
                }
            )))
        }
        scalar_value => Ok(native_context
            .convert_to_string(&scalar_value)?
            .get_byte_slice()
            .to_vec()),
    }
}

/// php-src's `php_trim()` of both ends, with its default characters.
fn trim_member_name(name_bytes: &[u8]) -> Vec<u8> {
    let is_trimmed = |name_byte: &u8| b" \t\n\r\0\x0B".contains(name_byte);
    let start_index = name_bytes
        .iter()
        .position(|name_byte| !is_trimmed(name_byte))
        .unwrap_or(name_bytes.len());
    let end_index = name_bytes
        .iter()
        .rposition(|name_byte| !is_trimmed(name_byte))
        .map_or(start_index, |last_index| last_index + 1);
    name_bytes[start_index..end_index.max(start_index)].to_vec()
}

/// php-src's `sxe_prop_dim_write()`: the node made or changed (null when
/// none), or the error. `new_value` is `None` when `get_property_ptr_ptr`
/// only makes the element.
fn write_member(
    native_context: &mut dyn NativeContext,
    sxe_object: &SxeObject,
    member_key: MemberKey,
    is_converted: bool,
    new_value: Option<PhpValue>,
    mut access_mode: AccessMode,
) -> Result<*mut xmlNode, NativeError> {
    let sxe_payload = sxe_object.read_payload();
    let iter_state = sxe_payload.read_iter_state();
    let member_key = match member_key {
        MemberKey::Missing if iter_state.iter_type == IterType::AttributeList => {
            return Err(NativeError::create_throw(
                "Error",
                "Cannot append to an attribute list",
            ));
        }
        MemberKey::Missing => {
            access_mode = AccessMode::Elements;
            MemberKey::Missing
        }
        MemberKey::Offset(member_offset) => {
            if iter_state.iter_type != IterType::AttributeList {
                access_mode = AccessMode::Elements;
            }
            MemberKey::Offset(member_offset)
        }
        MemberKey::Name(member_name) => {
            let member_name = if is_converted {
                trim_member_name(&member_name)
            } else {
                member_name
            };
            if member_name.is_empty() {
                return Err(NativeError::create_value_error(format!(
                    "Cannot create {} with an empty name",
                    if access_mode == AccessMode::Attributes {
                        "attribute"
                    } else {
                        "element"
                    }
                )));
            }
            MemberKey::Name(member_name)
        }
    };
    let own_node = sxe_payload.read_node()?;
    let mut current_node = own_node;
    let mut attribute_node: *mut xmlNode = std::ptr::null_mut();
    let mut has_name_test = false;
    let ns_prefix = iter_state.ns_prefix.as_deref();
    // SAFETY: live nodes of the object's tree; new nodes are linked in.
    unsafe {
        if iter_state.iter_type == IterType::AttributeList {
            access_mode = AccessMode::Attributes;
            attribute_node = sxe_payload.find_first_node();
            has_name_test = iter_state.iter_name.is_some();
        } else if iter_state.iter_type != IterType::ChildElement {
            let parent_node = current_node;
            current_node = sxe_payload.find_first_node();
            if !current_node.is_null() {
                attribute_node = read_attribute_list(current_node);
            }
            if member_key == MemberKey::Missing
                && !current_node.is_null()
                && !(*current_node).parent.is_null()
                && (*(*current_node).parent).type_ == libxml2_sys::XML_DOCUMENT_NODE
            {
                return Err(NativeError::create_value_error(
                    "Cannot append to an attribute list",
                ));
            }
            if access_mode == AccessMode::Attributes
                && current_node.is_null()
                && iter_state.iter_type == IterType::NamedElement
            {
                let name_c = make_c_name(iter_state.iter_name.as_deref().unwrap_or_default());
                current_node = libxml2_sys::xmlNewChild(
                    parent_node,
                    (*parent_node).ns,
                    name_c.as_ptr().cast(),
                    std::ptr::null(),
                );
                if !current_node.is_null() {
                    attribute_node = read_attribute_list(current_node);
                }
            }
        }
        let list_node = current_node;
        let written_text = match &new_value {
            Some(new_value) => Some(read_written_text(native_context, new_value, access_mode)?),
            None => None,
        };
        let written_c = written_text.as_deref().map(make_c_name);
        let written_pointer = written_c
            .as_ref()
            .map_or(std::ptr::null(), |written_c| written_c.as_ptr().cast());
        if current_node.is_null() {
            return Ok(std::ptr::null_mut());
        }
        invalidate_list_cache((*current_node).doc);
        let mut match_count = 0;
        let mut found_node: *mut xmlNode = std::ptr::null_mut();
        let mut element_count = 0;
        let mut attribute_index = 0;
        if access_mode == AccessMode::Attributes {
            let found_attribute =
                find_attribute(&iter_state, attribute_node, has_name_test, &member_key);
            if let MemberKey::Offset(member_offset) = member_key
                && found_attribute.is_null()
            {
                attribute_index = count_attribute_candidates(
                    &iter_state,
                    attribute_node,
                    has_name_test,
                    member_offset,
                );
            }
            if !found_attribute.is_null() {
                match_count = 1;
                found_node = found_attribute;
            }
        } else if member_key.is_offset_or_missing() {
            if (*current_node).type_ == libxml2_sys::XML_ATTRIBUTE_NODE {
                return Err(NativeError::create_throw(
                    "Error",
                    "Cannot create duplicate attribute",
                ));
            }
            if iter_state.iter_type == IterType::NoIteration {
                if let Some(member_offset) = member_key.read_offset()
                    && member_offset != 0
                {
                    native_context.report_warning(&format!(
                        "Cannot add element {} number {member_offset} when only 0 such elements exist",
                        String::from_utf8_lossy(read_node_text((*list_node).name))
                    ));
                    return Ok(std::ptr::null_mut());
                }
                found_node = current_node;
                match_count = 1;
            } else if let Some(member_offset) = member_key.read_offset() {
                found_node = find_element_by_offset(
                    &iter_state,
                    member_offset,
                    current_node,
                    &mut element_count,
                );
                if !found_node.is_null() {
                    match_count = 1;
                }
            }
        } else if let MemberKey::Name(member_name) = &member_key {
            let mut child_node = (*current_node).children;
            while !child_node.is_null() {
                if (*child_node).type_ != libxml2_sys::XML_TEXT_NODE
                    && is_name_equal((*child_node).name, member_name)
                    && match_namespace(child_node, ns_prefix, iter_state.is_prefix)
                {
                    found_node = child_node;
                    match_count += 1;
                }
                child_node = (*child_node).next;
            }
            current_node = std::ptr::null_mut();
        }
        if match_count == 1 {
            if let Some(written_text) = &written_text {
                loop {
                    let child_node = (*found_node).children;
                    if child_node.is_null() {
                        break;
                    }
                    libxml2_sys::xmlUnlinkNode(child_node);
                    // Freed only when no object holds it any more.
                    nphp_ext_libxml::free_node_resource(child_node);
                }
                change_node_text(found_node, written_text);
            }
            return Ok(found_node);
        }
        if match_count > 1 {
            native_context.report_warning(
                "Cannot assign to an array of nodes (duplicate subnodes or attr detected)",
            );
            return Ok(std::ptr::null_mut());
        }
        if access_mode == AccessMode::Elements {
            if current_node.is_null() {
                let new_node = match &member_key {
                    MemberKey::Name(member_name) => {
                        let name_c = make_c_name(member_name);
                        // The namespace is left to libxml2: the parent may
                        // be a document.
                        libxml2_sys::xmlNewTextChild(
                            list_node,
                            std::ptr::null_mut(),
                            name_c.as_ptr().cast(),
                            written_pointer,
                        )
                    }
                    _ => libxml2_sys::xmlNewTextChild(
                        (*list_node).parent,
                        (*list_node).ns,
                        (*list_node).name,
                        written_pointer,
                    ),
                };
                return Ok(new_node);
            }
            let member_offset = member_key.read_offset();
            if let Some(member_offset) = member_offset
                && (member_offset < 0 || element_count < member_offset)
            {
                native_context.report_warning(&format!(
                    "Cannot add element {} number {member_offset} when only {element_count} such elements exist",
                    String::from_utf8_lossy(read_node_text((*list_node).name))
                ));
            }
            if member_offset.is_some_and(|member_offset| member_offset < 0) {
                return Ok(std::ptr::null_mut());
            }
            return Ok(libxml2_sys::xmlNewTextChild(
                (*list_node).parent,
                (*list_node).ns,
                (*list_node).name,
                written_pointer,
            ));
        }
        match &member_key {
            MemberKey::Offset(member_offset) => {
                native_context.report_warning(&format!(
                    "Cannot change attribute number {member_offset} when only {attribute_index} attributes exist"
                ));
                Ok(std::ptr::null_mut())
            }
            MemberKey::Name(member_name) => {
                let name_c = make_c_name(member_name);
                Ok(
                    libxml2_sys::xmlNewProp(current_node, name_c.as_ptr().cast(), written_pointer)
                        .cast(),
                )
            }
            MemberKey::Missing => Ok(std::ptr::null_mut()),
        }
    }
}

/// How many attributes the n-th attribute search passed (php-src's
/// `nodendx` after the loop), for the warning when there is no n-th.
///
/// # Safety
/// `first_attribute` is null or a live attribute list.
unsafe fn count_attribute_candidates(
    iter_state: &IterState,
    first_attribute: *mut xmlNode,
    has_name_test: bool,
    member_offset: i64,
) -> i64 {
    let iter_name = iter_state.iter_name.as_deref().unwrap_or_default();
    let mut attribute_node = first_attribute;
    let mut attribute_index = 0;
    // SAFETY: as the caller promises.
    unsafe {
        while !attribute_node.is_null() && attribute_index <= member_offset {
            if (!has_name_test || is_name_equal((*attribute_node).name, iter_name))
                && match_namespace(
                    attribute_node,
                    iter_state.ns_prefix.as_deref(),
                    iter_state.is_prefix,
                )
            {
                attribute_index += 1;
            }
            attribute_node = (*attribute_node).next;
        }
    }
    attribute_index
}

/// A NUL-terminated copy (cut at an inner NUL byte, as C sees it).
pub(crate) fn make_c_name(name_bytes: &[u8]) -> std::ffi::CString {
    std::ffi::CString::new(cut_c_name(name_bytes)).unwrap_or_default()
}

/// php-src's `change_node_zval()`: the text, with `&` and friends
/// escaped, becomes the node's content.
///
/// # Safety
/// `node_pointer` is a live node.
unsafe fn change_node_text(node_pointer: *mut xmlNode, written_text: &[u8]) {
    let text_c = make_c_name(written_text);
    // SAFETY: as the caller promises; the buffer is freed here.
    unsafe {
        let encoded_text =
            libxml2_sys::xmlEncodeEntitiesReentrant((*node_pointer).doc, text_c.as_ptr().cast());
        if !encoded_text.is_null() {
            libxml2_sys::xmlNodeSetContent(node_pointer, encoded_text);
            libxml2_sys::nphp_xml_free(encoded_text.cast());
        }
    }
}

fn check_element_property(
    _native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
    check_kind: PropertyCheckKind,
) -> Option<Result<bool, NativeError>> {
    let sxe_object = find_sxe(object_handle)?;
    Some(check_member(
        &sxe_object,
        MemberKey::Name(property_name.get_byte_slice().to_vec()),
        check_kind == PropertyCheckKind::NotEmpty,
        AccessMode::Elements,
    ))
}

fn check_element_dimension(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    dimension_key: &PhpValue,
    check_kind: PropertyCheckKind,
) -> Option<Result<bool, NativeError>> {
    let sxe_object = find_sxe(object_handle)?;
    Some(
        read_member_key(native_context, Some(dimension_key)).and_then(|member_key| {
            check_member(
                &sxe_object,
                member_key,
                check_kind == PropertyCheckKind::NotEmpty,
                AccessMode::Attributes,
            )
        }),
    )
}

/// Whether a text is what `empty()` sees as empty: none, `""` or `"0"`.
fn is_empty_text(text_bytes: &[u8]) -> bool {
    text_bytes.is_empty() || text_bytes == b"0"
}

/// php-src's `sxe_prop_dim_exists()`.
fn check_member(
    sxe_object: &SxeObject,
    member_key: MemberKey,
    checks_empty: bool,
    mut access_mode: AccessMode,
) -> Result<bool, NativeError> {
    let sxe_payload = sxe_object.read_payload();
    let iter_state = sxe_payload.read_iter_state();
    let own_node = sxe_payload.read_node()?;
    let mut current_node = own_node;
    if member_key.read_offset().is_some() && iter_state.iter_type != IterType::AttributeList {
        access_mode = AccessMode::Elements;
        if iter_state.iter_type == IterType::ChildElement {
            current_node = sxe_payload.find_first_node();
        }
    }
    let mut attribute_node: *mut xmlNode = std::ptr::null_mut();
    let mut has_name_test = false;
    // SAFETY: live nodes of the object's tree.
    unsafe {
        if iter_state.iter_type == IterType::AttributeList {
            access_mode = AccessMode::Attributes;
            current_node = sxe_payload.find_first_node();
            attribute_node = current_node;
            has_name_test = iter_state.iter_name.is_some();
        } else if iter_state.iter_type != IterType::ChildElement {
            current_node = sxe_payload.find_first_node();
            if !current_node.is_null() {
                attribute_node = read_attribute_list(current_node);
            }
        }
        if current_node.is_null() {
            return Ok(false);
        }
        if access_mode == AccessMode::Attributes {
            let found_attribute =
                find_attribute(&iter_state, attribute_node, has_name_test, &member_key);
            if found_attribute.is_null() {
                return Ok(false);
            }
            if checks_empty {
                let text_child = (*found_attribute).children;
                if text_child.is_null() || is_empty_text(read_node_text((*text_child).content)) {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        let found_node = match &member_key {
            MemberKey::Offset(member_offset) => {
                if iter_state.iter_type == IterType::ChildElement {
                    current_node = sxe_payload.find_first_node();
                }
                let mut element_count = 0;
                find_element_by_offset(
                    &iter_state,
                    *member_offset,
                    current_node,
                    &mut element_count,
                )
            }
            MemberKey::Name(member_name) => {
                find_element_by_name(&iter_state, (*current_node).children, member_name)
            }
            MemberKey::Missing => std::ptr::null_mut(),
        };
        if found_node.is_null() {
            return Ok(false);
        }
        if checks_empty {
            let first_child = (*found_node).children;
            if first_child.is_null()
                || ((*first_child).type_ == libxml2_sys::XML_TEXT_NODE
                    && (*first_child).next.is_null()
                    && is_empty_text(read_node_text((*first_child).content)))
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn unset_element_property(
    _native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
) -> Option<Result<(), NativeError>> {
    let sxe_object = find_sxe(object_handle)?;
    Some(delete_member(
        &sxe_object,
        MemberKey::Name(property_name.get_byte_slice().to_vec()),
        AccessMode::Elements,
    ))
}

fn unset_element_dimension(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    dimension_key: &PhpValue,
) -> Option<Result<(), NativeError>> {
    let sxe_object = find_sxe(object_handle)?;
    Some(
        read_member_key(native_context, Some(dimension_key))
            .and_then(|member_key| delete_member(&sxe_object, member_key, AccessMode::Attributes)),
    )
}

/// php-src's `sxe_unlink_node()`: the node leaves the tree, and is freed
/// unless an object still holds it.
///
/// # Safety
/// `node_pointer` is a live node.
unsafe fn unlink_element_node(node_pointer: *mut xmlNode) {
    // SAFETY: as the caller promises.
    unsafe {
        libxml2_sys::xmlUnlinkNode(node_pointer);
        nphp_ext_libxml::free_node_resource(node_pointer);
    }
}

/// php-src's `sxe_prop_dim_delete()`.
fn delete_member(
    sxe_object: &SxeObject,
    member_key: MemberKey,
    mut access_mode: AccessMode,
) -> Result<(), NativeError> {
    let sxe_payload = sxe_object.read_payload();
    let iter_state = sxe_payload.read_iter_state();
    let own_node = sxe_payload.read_node()?;
    let mut current_node = own_node;
    if member_key.read_offset().is_some() && iter_state.iter_type != IterType::AttributeList {
        access_mode = AccessMode::Elements;
        if iter_state.iter_type == IterType::ChildElement {
            current_node = sxe_payload.find_first_node();
        }
    }
    let mut attribute_node: *mut xmlNode = std::ptr::null_mut();
    let mut has_name_test = false;
    // SAFETY: live nodes of the object's tree.
    unsafe {
        if iter_state.iter_type == IterType::AttributeList {
            access_mode = AccessMode::Attributes;
            current_node = sxe_payload.find_first_node();
            attribute_node = current_node;
            has_name_test = iter_state.iter_name.is_some();
        } else if iter_state.iter_type != IterType::ChildElement {
            current_node = sxe_payload.find_first_node();
            if !current_node.is_null() {
                attribute_node = read_attribute_list(current_node);
            }
        }
        if current_node.is_null() {
            return Ok(());
        }
        invalidate_list_cache((*current_node).doc);
        if access_mode == AccessMode::Attributes {
            let found_attribute =
                find_attribute(&iter_state, attribute_node, has_name_test, &member_key);
            if !found_attribute.is_null() {
                unlink_element_node(found_attribute);
            }
            return Ok(());
        }
        match &member_key {
            MemberKey::Offset(member_offset) => {
                if iter_state.iter_type == IterType::ChildElement {
                    current_node = sxe_payload.find_first_node();
                }
                let mut element_count = 0;
                let found_node = find_element_by_offset(
                    &iter_state,
                    *member_offset,
                    current_node,
                    &mut element_count,
                );
                if !found_node.is_null() {
                    unlink_element_node(found_node);
                }
            }
            MemberKey::Name(member_name) => {
                let mut child_node = (*current_node).children;
                while !child_node.is_null() {
                    let next_node = (*child_node).next;
                    if (*child_node).type_ != libxml2_sys::XML_TEXT_NODE
                        && is_name_equal((*child_node).name, member_name)
                        && match_namespace(
                            child_node,
                            iter_state.ns_prefix.as_deref(),
                            iter_state.is_prefix,
                        )
                    {
                        unlink_element_node(child_node);
                    }
                    child_node = next_node;
                }
            }
            MemberKey::Missing => {}
        }
    }
    Ok(())
}

fn collect_element_properties(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
) -> Option<Result<PhpArray, NativeError>> {
    let sxe_object = find_sxe(object_handle)?;
    // php-src keeps the table in the object until the next build.
    sxe_object.read_payload().clear_property_cache();
    Some(
        build_property_table(native_context, &sxe_object, false).inspect(|property_table| {
            sxe_object
                .read_payload()
                .set_property_cache(property_table.clone());
        }),
    )
}

/// php-src's `sxe_properties_add()`: a second element of a name turns
/// the entry into a list.
fn add_named_entry(property_table: &mut PhpArray, entry_name: &[u8], entry_value: PhpValue) {
    let entry_key = ArrayKey::String(PhpString::from(entry_name));
    match property_table.get_value_mut(&entry_key) {
        // Changed in place: a list of many elements stays linear to build.
        Some(PhpValue::Array(entry_list)) => {
            let _ = entry_list.push_value(entry_value);
        }
        Some(old_value) => {
            let first_value = std::mem::take(old_value);
            *old_value = PhpValue::Array(PhpArray::create_list(vec![first_value, entry_value]));
        }
        None => property_table.set_value(entry_key, entry_value),
    }
}

/// php-src's `get_base_node_value()`: an element with only text is its
/// text, any other an object.
fn read_base_node_value(
    native_context: &mut dyn NativeContext,
    sxe_object: &SxeObject,
    node_pointer: *mut xmlNode,
    iter_state: &IterState,
) -> NativeResult {
    // SAFETY: a live node of the object's tree.
    unsafe {
        let first_child = (*node_pointer).children;
        if !first_child.is_null()
            && (*first_child).type_ == libxml2_sys::XML_TEXT_NODE
            && libxml2_sys::xmlIsBlankNode(first_child) == 0
        {
            let text_bytes = read_list_text((*node_pointer).doc, first_child).unwrap_or_default();
            return Ok(PhpValue::String(PhpString::from(text_bytes)));
        }
    }
    create_child_value(
        native_context,
        sxe_object,
        node_pointer,
        IterType::NoIteration,
        None,
        iter_state.ns_prefix.as_deref(),
        iter_state.is_prefix,
    )
}

/// php-src's `sxe_get_prop_hash()`: what `var_dump()` (`is_debug`),
/// `var_export()`, `(array)` and `json_encode()` show.
pub(crate) fn build_property_table(
    native_context: &mut dyn NativeContext,
    sxe_object: &SxeObject,
    is_debug: bool,
) -> Result<PhpArray, NativeError> {
    let mut property_table = PhpArray::create_empty();
    let sxe_payload = sxe_object.read_payload();
    let iter_state = sxe_payload.read_iter_state();
    let own_node = sxe_payload.read_node()?;
    let ns_prefix = iter_state.ns_prefix.as_deref();
    // SAFETY: live nodes of the object's tree.
    unsafe {
        if is_debug || iter_state.iter_type != IterType::ChildElement {
            let mut current_node = own_node;
            if iter_state.iter_type == IterType::NamedElement {
                current_node = sxe_payload.find_first_node();
            }
            if !current_node.is_null() && (*current_node).type_ != libxml2_sys::XML_ENTITY_DECL {
                let has_name_test = iter_state.iter_name.is_some()
                    && iter_state.iter_type == IterType::AttributeList;
                let iter_name = iter_state.iter_name.as_deref().unwrap_or_default();
                let mut attribute_table: Option<PhpArray> = None;
                let mut attribute_node = read_attribute_list(current_node);
                while !attribute_node.is_null() {
                    if (!has_name_test || is_name_equal((*attribute_node).name, iter_name))
                        && match_namespace(attribute_node, ns_prefix, iter_state.is_prefix)
                    {
                        let attribute_text =
                            read_list_text(sxe_payload.get_document(), (*attribute_node).children)
                                .unwrap_or_default();
                        attribute_table
                            .get_or_insert_with(PhpArray::create_empty)
                            .set_value(
                                ArrayKey::create_from_string(PhpString::from(read_node_text(
                                    (*attribute_node).name,
                                ))),
                                PhpValue::String(PhpString::from(attribute_text)),
                            );
                    }
                    attribute_node = (*attribute_node).next;
                }
                if let Some(attribute_table) = attribute_table {
                    add_named_entry(
                        &mut property_table,
                        b"@attributes",
                        PhpValue::Array(attribute_table),
                    );
                }
            }
        }
        let mut current_node = sxe_payload.find_first_node();
        if current_node.is_null() || iter_state.iter_type == IterType::AttributeList {
            return Ok(property_table);
        }
        let mut uses_iterator = false;
        if (*current_node).type_ == libxml2_sys::XML_ATTRIBUTE_NODE {
            let attribute_text =
                read_list_text((*current_node).doc, (*current_node).children).unwrap_or_default();
            let _ = property_table.push_value(PhpValue::String(PhpString::from(attribute_text)));
            return Ok(property_table);
        }
        if iter_state.iter_type != IterType::ChildElement {
            let parent_node = (*current_node).parent;
            if iter_state.iter_type == IterType::NoIteration
                || (*current_node).children.is_null()
                || parent_node.is_null()
                || (*current_node).next.is_null()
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
            let node_type = (*current_node).type_;
            let is_lone_node = (*current_node).children.is_null()
                && (*current_node).prev.is_null()
                && (*current_node).next.is_null()
                && libxml2_sys::xmlIsBlankNode(current_node) == 0;
            let mut is_skipped = false;
            if !is_lone_node {
                is_skipped = node_type == libxml2_sys::XML_TEXT_NODE;
            } else if node_type == libxml2_sys::XML_TEXT_NODE {
                if !read_node_text((*current_node).content).is_empty() {
                    let node_text =
                        read_list_text((*current_node).doc, current_node).unwrap_or_default();
                    let _ = property_table.push_value(PhpValue::String(PhpString::from(node_text)));
                }
                is_skipped = true;
            }
            if !is_skipped
                && !(node_type == libxml2_sys::XML_ELEMENT_NODE
                    && !match_namespace(current_node, ns_prefix, iter_state.is_prefix))
                && !(*current_node).name.is_null()
            {
                let node_name = read_node_text((*current_node).name).to_vec();
                let node_value =
                    read_base_node_value(native_context, sxe_object, current_node, &iter_state)?;
                if uses_iterator {
                    let _ = property_table.push_value(node_value);
                } else {
                    add_named_entry(&mut property_table, &node_name, node_value);
                }
            }
            // Entity declarations are linked to each other: going on would
            // walk the DTD (php-src stops too).
            if node_type == libxml2_sys::XML_ENTITY_DECL {
                break;
            }
            current_node = if uses_iterator {
                fetch_iter_node(&iter_state, (*current_node).next)
            } else {
                (*current_node).next
            };
        }
    }
    Ok(property_table)
}
