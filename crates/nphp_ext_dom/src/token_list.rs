//! `Dom\\TokenList`, the `classList` of a modern element, ported from
//! php-src's `token_list.c`.
//!
//! php-src caches the token set and parses the `class` attribute again
//! when it changed; the set here is parsed from the attribute on every
//! use, which gives the same results.

use std::rc::Rc;

use nphp_ext_api::nphp_runtime::php_object::find_live_object;
use nphp_ext_api::{
    InternalIteratorPayload, IterationCursor, NativeContext, NativeContextShortcut, NativeError,
    NativeResult, ObjectHandle, ObjectPayload, PhpString, PhpValue, create_internal_iterator,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::xmlNode;

use crate::dom_object::{
    ClassFamily, DomObject, DomPayload, INVALID_CHARACTER_ERR, SYNTAX_ERR, create_dom_exception,
    read_this_object, take_text,
};
use crate::node_list::parse_ordered_set;
use crate::tree_edit::set_attribute_value;

/// `Dom\\Element::$classList` (php-src's `dom_element_class_list_read()`):
/// the element's one token list.
pub(crate) fn read_class_list(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    let cached_id = dom_object.read_payload().class_list_id.get();
    if cached_id != 0
        && let Some(cached_object) = find_live_object(cached_id)
        && let Some(cached_dom) = DomObject::find_dom_object(&cached_object)
        && read_list_element(&cached_dom) == dom_object.get_node()
    {
        return Ok(PhpValue::Object(cached_object));
    }
    let token_object = native_context.create_bare_object("Dom\\TokenList")?;
    if let Some(token_dom) = DomObject::find_dom_object(&token_object) {
        let token_payload = token_dom.read_payload();
        *token_payload.document_holder.borrow_mut() = dom_object.read_holder();
        // The list keeps its element's object (and so its node) alive;
        // the element only remembers the list's id.
        *token_payload.parent_object.borrow_mut() = Some(dom_object.object_handle.clone());
    }
    dom_object
        .read_payload()
        .class_list_id
        .set(token_object.get_object_id());
    Ok(PhpValue::Object(token_object))
}

/// The `class` attribute's value, `None` without one (php-src's
/// `dom_token_list_get_class_value()`).
fn read_class_value(element_node: *mut xmlNode) -> Option<Vec<u8>> {
    if element_node.is_null() {
        return None;
    }
    // SAFETY: a live element.
    unsafe {
        let class_attribute =
            libxml2_sys::xmlHasNsProp(element_node, c"class".as_ptr().cast(), std::ptr::null());
        if class_attribute.is_null() || (*class_attribute).children.is_null() {
            return None;
        }
        Some(take_text(libxml2_sys::xmlNodeGetContent(class_attribute.cast())).unwrap_or_default())
    }
}

/// The token set (php-src's `dom_token_list_ensure_set_up_to_date()`).
fn read_token_set(element_node: *mut xmlNode) -> Vec<Vec<u8>> {
    match read_class_value(element_node) {
        Some(class_bytes) => parse_ordered_set(&class_bytes, false),
        None => Vec::new(),
    }
}

/// php-src's `dom_token_list_update()`: writes the set back.
fn write_token_set(dom_object: &DomObject, token_set: &[Vec<u8>]) {
    let element_node = read_list_element(dom_object);
    if read_class_value(element_node).is_none() && token_set.is_empty() {
        // SAFETY: a live element.
        let has_attribute = unsafe {
            !libxml2_sys::xmlHasNsProp(element_node, c"class".as_ptr().cast(), std::ptr::null())
                .is_null()
        };
        if !has_attribute {
            return;
        }
    }
    let serialized_value = token_set.join(&b' ');
    set_attribute_value(
        element_node,
        std::ptr::null_mut(),
        b"class",
        &serialized_value,
    );
    dom_object.invalidate_list_cache();
}

/// The element of a token list (through the element object it keeps).
fn read_list_element(list_object: &DomObject) -> *mut xmlNode {
    match &*list_object.read_payload().parent_object.borrow() {
        Some(element_object) => DomObject::find_dom_object(element_object)
            .map_or(std::ptr::null_mut(), |element_dom| element_dom.get_node()),
        None => std::ptr::null_mut(),
    }
}

/// `$this` (a token list) and its element.
fn read_this_list(
    native_context: &mut dyn NativeContext,
) -> Result<(DomObject, *mut xmlNode), NativeError> {
    let list_object = read_this_object(native_context)?;
    let element_node = read_list_element(&list_object);
    if element_node.is_null() {
        return Err(NativeError::create_throw(
            "Error",
            "Couldn't fetch Dom\\TokenList",
        ));
    }
    Ok((list_object, element_node))
}

pub(crate) fn read_token_list_length(
    _native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    Ok(PhpValue::Int(
        read_token_set(read_list_element(dom_object)).len() as i64,
    ))
}

pub(crate) fn read_token_list_value(
    _native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    Ok(PhpValue::String(PhpString::from(
        read_class_value(read_list_element(dom_object)).unwrap_or_default(),
    )))
}

pub(crate) fn write_token_list_value(
    _native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    let PhpValue::String(value_text) = new_value else {
        return Ok(());
    };
    if value_text.get_byte_slice().contains(&0) {
        return Err(NativeError::create_value_error(
            "Value must not contain any null bytes",
        ));
    }
    let element_node = read_list_element(dom_object);
    if element_node.is_null() {
        return Ok(());
    }
    set_attribute_value(
        element_node,
        std::ptr::null_mut(),
        b"class",
        value_text.get_byte_slice(),
    );
    dom_object.invalidate_list_cache();
    Ok(())
}

/// php-src's `dom_validate_token()`.
fn check_token(
    native_context: &mut dyn NativeContext,
    token_bytes: &[u8],
) -> Result<(), NativeError> {
    if token_bytes.is_empty() {
        return Err(create_dom_exception(
            native_context,
            SYNTAX_ERR,
            "The empty string is not a valid token",
        ));
    }
    if token_bytes
        .iter()
        .any(|token_byte| matches!(token_byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c))
    {
        return Err(create_dom_exception(
            native_context,
            INVALID_CHARACTER_ERR,
            "The token must not contain any ASCII whitespace",
        ));
    }
    Ok(())
}

/// A token argument without NUL bytes (`Z_PARAM_PATH_STR`).
fn read_token_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> Result<Vec<u8>, NativeError> {
    let token_text = native_context.read_string_argument(parameter_index);
    if token_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            parameter_name,
            "must not contain any null bytes",
        ));
    }
    Ok(token_text.get_byte_slice().to_vec())
}

/// The variadic tokens of `add()` and `remove()`, checked.
fn read_token_arguments(
    native_context: &mut dyn NativeContext,
) -> Result<Vec<Vec<u8>>, NativeError> {
    // The variadic parameter reads as the array of its (string) arguments.
    let argument_items: Vec<PhpValue> = match native_context.read_argument(0).resolve_reference() {
        PhpValue::Array(argument_array) => argument_array
            .iterate_entry_items()
            .map(|(_, entry_value)| entry_value.resolve_reference())
            .collect(),
        _ => Vec::new(),
    };
    let mut token_items = Vec::with_capacity(argument_items.len());
    for (argument_index, argument_value) in argument_items.into_iter().enumerate() {
        let token_bytes = match argument_value {
            PhpValue::String(token_text) => token_text.get_byte_slice().to_vec(),
            other_value => native_context
                .convert_to_string(&other_value)?
                .get_byte_slice()
                .to_vec(),
        };
        if token_bytes.contains(&0) {
            // A variadic argument's error names no parameter.
            return Err(NativeError::create_throw(
                "ValueError",
                format!(
                    "{}(): Argument #{} must not contain any null bytes",
                    native_context.get_function_name(),
                    argument_index + 1
                ),
            ));
        }
        token_items.push(token_bytes);
    }
    for token_bytes in &token_items {
        check_token(native_context, token_bytes)?;
    }
    Ok(token_items)
}

pub(crate) fn run_token_list_item(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, element_node) = read_this_list(native_context)?;
    let item_index = native_context.read_int_argument(0);
    Ok(read_token_item(element_node, item_index))
}

fn read_token_item(element_node: *mut xmlNode, item_index: i64) -> PhpValue {
    let token_set = read_token_set(element_node);
    match usize::try_from(item_index)
        .ok()
        .and_then(|item_index| token_set.get(item_index))
    {
        Some(token_bytes) => PhpValue::String(PhpString::from(token_bytes.as_slice())),
        None => PhpValue::Null,
    }
}

pub(crate) fn run_token_list_contains(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, element_node) = read_this_list(native_context)?;
    let token_bytes = read_token_argument(native_context, 0, "token")?;
    Ok(PhpValue::Bool(
        read_token_set(element_node).contains(&token_bytes),
    ))
}

pub(crate) fn run_token_list_add(native_context: &mut dyn NativeContext) -> NativeResult {
    let token_items = read_token_arguments(native_context)?;
    let (dom_object, element_node) = read_this_list(native_context)?;
    let mut token_set = read_token_set(element_node);
    for token_bytes in token_items {
        if !token_set.contains(&token_bytes) {
            token_set.push(token_bytes);
        }
    }
    write_token_set(&dom_object, &token_set);
    Ok(PhpValue::Null)
}

pub(crate) fn run_token_list_remove(native_context: &mut dyn NativeContext) -> NativeResult {
    let token_items = read_token_arguments(native_context)?;
    let (dom_object, element_node) = read_this_list(native_context)?;
    let mut token_set = read_token_set(element_node);
    token_set.retain(|set_token| !token_items.contains(set_token));
    write_token_set(&dom_object, &token_set);
    Ok(PhpValue::Null)
}

pub(crate) fn run_token_list_toggle(native_context: &mut dyn NativeContext) -> NativeResult {
    let token_bytes = read_token_argument(native_context, 0, "token")?;
    let force_value = match native_context.read_argument(1).resolve_reference() {
        PhpValue::Null => None,
        other_value => Some(native_context.convert_to_bool(&other_value)),
    };
    check_token(native_context, &token_bytes)?;
    let (dom_object, element_node) = read_this_list(native_context)?;
    let mut token_set = read_token_set(element_node);
    if let Some(found_index) = token_set
        .iter()
        .position(|set_token| *set_token == token_bytes)
    {
        if force_value != Some(true) {
            token_set.remove(found_index);
            write_token_set(&dom_object, &token_set);
            return Ok(PhpValue::Bool(false));
        }
        return Ok(PhpValue::Bool(true));
    }
    if force_value != Some(false) {
        token_set.push(token_bytes);
        write_token_set(&dom_object, &token_set);
        return Ok(PhpValue::Bool(true));
    }
    Ok(PhpValue::Bool(false))
}

pub(crate) fn run_token_list_replace(native_context: &mut dyn NativeContext) -> NativeResult {
    let token_bytes = read_token_argument(native_context, 0, "token")?;
    let new_token = read_token_argument(native_context, 1, "newToken")?;
    check_token(native_context, &token_bytes)?;
    check_token(native_context, &new_token)?;
    let (dom_object, element_node) = read_this_list(native_context)?;
    let mut token_set = read_token_set(element_node);
    let Some(found_index) = token_set
        .iter()
        .position(|set_token| *set_token == token_bytes)
    else {
        return Ok(PhpValue::Bool(false));
    };
    if token_set.contains(&new_token) {
        if new_token != token_bytes {
            token_set.remove(found_index);
        }
    } else {
        token_set[found_index] = new_token;
    }
    write_token_set(&dom_object, &token_set);
    Ok(PhpValue::Bool(true))
}

pub(crate) fn run_token_list_supports(native_context: &mut dyn NativeContext) -> NativeResult {
    read_token_argument(native_context, 0, "token")?;
    Err(NativeError::create_type_error(
        "Attribute \"class\" does not define any supported tokens",
    ))
}

pub(crate) fn run_token_list_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, element_node) = read_this_list(native_context)?;
    Ok(PhpValue::Int(read_token_set(element_node).len() as i64))
}

pub(crate) fn run_token_list_get_iterator(native_context: &mut dyn NativeContext) -> NativeResult {
    let (dom_object, _) = read_this_list(native_context)?;
    let iterator_object = create_internal_iterator(
        native_context,
        Box::new(TokenCursor::create_cursor(dom_object.object_handle.clone())),
    )?;
    Ok(PhpValue::Object(iterator_object))
}

/// `$classList[$offset]` (php-src's `dom_token_list_read_dimension()`).
pub(crate) fn read_token_dimension(
    native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    offset_value: &PhpValue,
) -> NativeResult {
    let item_index = match offset_value {
        PhpValue::Int(item_index) => *item_index,
        PhpValue::Bool(is_true) => i64::from(*is_true),
        PhpValue::Float(float_value) => {
            crate::node_list::convert_float_offset(native_context, *float_value)
        }
        PhpValue::String(offset_text) => {
            let offset_bytes = offset_text.get_byte_slice();
            let is_numeric = !offset_bytes.is_empty()
                && (offset_bytes == b"0"
                    || (offset_bytes[0] != b'0' && offset_bytes.iter().all(u8::is_ascii_digit)));
            match std::str::from_utf8(offset_bytes)
                .ok()
                .filter(|_| is_numeric)
                .and_then(|offset_text| offset_text.parse::<i64>().ok())
            {
                Some(item_index) => item_index,
                None => return Err(create_offset_error(offset_value)),
            }
        }
        _ => return Err(create_offset_error(offset_value)),
    };
    Ok(read_token_item(read_list_element(dom_object), item_index))
}

fn create_offset_error(offset_value: &PhpValue) -> NativeError {
    crate::node_list::create_illegal_offset_error("Dom\\TokenList", offset_value)
}

/// A `foreach` over a token list (php-src's `dom_token_list_it`).
struct TokenCursor {
    list_object: ObjectHandle,
    item_index: usize,
}

impl TokenCursor {
    fn create_cursor(list_object: ObjectHandle) -> TokenCursor {
        TokenCursor {
            list_object,
            item_index: 0,
        }
    }

    fn read_token_set(&self) -> Vec<Vec<u8>> {
        match DomObject::find_dom_object(&self.list_object) {
            Some(list_dom) => read_token_set(read_list_element(&list_dom)),
            None => Vec::new(),
        }
    }
}

impl IterationCursor for TokenCursor {
    fn rewind_cursor(&mut self, _: &mut dyn NativeContext) -> Result<(), NativeError> {
        self.item_index = 0;
        Ok(())
    }

    fn is_cursor_valid(&mut self, _: &mut dyn NativeContext) -> Result<bool, NativeError> {
        Ok(self.item_index < self.read_token_set().len())
    }

    fn read_cursor_value(&mut self, _: &mut dyn NativeContext) -> NativeResult {
        Ok(match self.read_token_set().get(self.item_index) {
            Some(token_bytes) => PhpValue::String(PhpString::from(token_bytes.as_slice())),
            None => PhpValue::Null,
        })
    }

    fn read_cursor_key(&mut self, _: &mut dyn NativeContext) -> NativeResult {
        Ok(PhpValue::Int(self.item_index as i64))
    }

    fn move_cursor_forward(&mut self, _: &mut dyn NativeContext) -> Result<(), NativeError> {
        self.item_index += 1;
        Ok(())
    }
}

/// The cursor of a token list's `foreach`.
pub(crate) fn create_token_iteration(
    dom_payload: &DomPayload,
    object_handle: &ObjectHandle,
) -> Option<Rc<dyn ObjectPayload>> {
    if dom_payload.class_family != ClassFamily::TokenList {
        return None;
    }
    Some(InternalIteratorPayload::create_payload(Box::new(
        TokenCursor::create_cursor(object_handle.clone()),
    )))
}
