//! `querySelector()`, `querySelectorAll()`, `matches()` and `closest()`
//! of the modern DOM, ported from php-src's
//! `parentnode/css_selectors.c`: lexbor's selector engine (php-src's
//! adapted copy, built by build.rs) matches on the libxml2 tree.

use std::ffi::{c_char, c_int, c_void};

use nphp_ext_api::{NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpValue};
use nphp_libxml2_sys::xmlNode;

use crate::dom_object::{
    INVALID_STATE_ERR, NOT_SUPPORTED_ERR, SYNTAX_ERR, create_dom_exception, create_node_value,
    read_byte_pointer, read_this_node,
};
use crate::node_list::{ListKind, create_list_object};

type FoundNodeFn = unsafe extern "C" fn(found_context: *mut c_void, found_node: *const xmlNode);

unsafe extern "C" {
    fn nphp_css_run(
        root_node: *const xmlNode,
        selector_text: *const u8,
        selector_length: usize,
        is_quirks_mode: c_int,
        query_kind: c_int,
        found_callback: FoundNodeFn,
        found_context: *mut c_void,
        message_out: *mut c_char,
        message_capacity: usize,
    ) -> c_int;
}

const CSS_SYNTAX_ERROR: c_int = 1;
const CSS_UNSUPPORTED: c_int = 2;
const CSS_NOT_SUPPORTED: c_int = 3;

/// The kinds of query `nphp_css_run()` runs.
#[derive(Clone, Copy)]
enum QueryKind {
    FirstMatch = 0,
    AllMatches = 1,
    SelfMatch = 2,
    ClosestMatch = 3,
}

unsafe extern "C" fn collect_found_node(found_context: *mut c_void, found_node: *const xmlNode) {
    // SAFETY: the context is the list `run_css_query()` passes.
    unsafe {
        (*found_context.cast::<Vec<*mut xmlNode>>()).push(found_node.cast_mut());
    }
}

/// Runs a query from `root_node`: the matching nodes, or the error.
fn run_css_query(
    native_context: &mut dyn NativeContext,
    root_node: *mut xmlNode,
    selector_bytes: &[u8],
    query_kind: QueryKind,
) -> Result<Vec<*mut xmlNode>, NativeError> {
    let mut found_items: Vec<*mut xmlNode> = Vec::new();
    let mut message_buffer = [0 as c_char; 512];
    // SAFETY: a live node; the buffers outlive the call.
    let run_outcome = unsafe {
        let is_quirks = crate::namespace_map::read_quirks_mode((*root_node).doc) != 0;
        nphp_css_run(
            root_node,
            read_byte_pointer(selector_bytes),
            selector_bytes.len(),
            c_int::from(is_quirks),
            query_kind as c_int,
            collect_found_node,
            (&mut found_items as *mut Vec<*mut xmlNode>).cast(),
            message_buffer.as_mut_ptr(),
            message_buffer.len(),
        )
    };
    let message_text = {
        let message_end = message_buffer
            .iter()
            .position(|message_byte| *message_byte == 0)
            .unwrap_or(message_buffer.len());
        let message_bytes: Vec<u8> = message_buffer[..message_end]
            .iter()
            .map(|message_byte| *message_byte as u8)
            .collect();
        String::from_utf8_lossy(&message_bytes).into_owned()
    };
    match run_outcome {
        0 => Ok(found_items),
        CSS_SYNTAX_ERROR => Err(create_dom_exception(
            native_context,
            SYNTAX_ERR,
            &message_text,
        )),
        CSS_UNSUPPORTED => Err(native_context.create_argument_error(
            "ValueError",
            1,
            "selectors",
            "contains an unsupported selector",
        )),
        CSS_NOT_SUPPORTED => Err(create_dom_exception(
            native_context,
            NOT_SUPPORTED_ERR,
            &message_text,
        )),
        _ => Err(create_dom_exception(
            native_context,
            INVALID_STATE_ERR,
            crate::dom_object::describe_error_code(INVALID_STATE_ERR),
        )),
    }
}

/// `querySelector()` of documents, fragments and elements.
pub(crate) fn run_query_selector(native_context: &mut dyn NativeContext) -> NativeResult {
    let selector_text = native_context.read_string_argument(0);
    let (this_object, this_node) = read_this_node(native_context)?;
    let found_items = run_css_query(
        native_context,
        this_node,
        selector_text.get_byte_slice(),
        QueryKind::FirstMatch,
    )?;
    match found_items.first() {
        Some(found_node) => create_node_value(native_context, *found_node, Some(&this_object)),
        None => Ok(PhpValue::Null),
    }
}

/// `querySelectorAll()`: a `Dom\\NodeList` of the matches.
pub(crate) fn run_query_selector_all(native_context: &mut dyn NativeContext) -> NativeResult {
    let selector_text = native_context.read_string_argument(0);
    let (this_object, this_node) = read_this_node(native_context)?;
    let found_items = run_css_query(
        native_context,
        this_node,
        selector_text.get_byte_slice(),
        QueryKind::AllMatches,
    )?;
    let mut node_items = Vec::with_capacity(found_items.len());
    for found_node in found_items {
        node_items.push(create_node_value(
            native_context,
            found_node,
            Some(&this_object),
        )?);
    }
    create_list_object(native_context, &this_object, ListKind::NodeSet(node_items))
}

/// `Dom\\Element::matches()`.
pub(crate) fn run_element_matches(native_context: &mut dyn NativeContext) -> NativeResult {
    let selector_text = native_context.read_string_argument(0);
    let (_, this_node) = read_this_node(native_context)?;
    let found_items = run_css_query(
        native_context,
        this_node,
        selector_text.get_byte_slice(),
        QueryKind::SelfMatch,
    )?;
    Ok(PhpValue::Bool(!found_items.is_empty()))
}

/// `Dom\\Element::closest()`.
pub(crate) fn run_element_closest(native_context: &mut dyn NativeContext) -> NativeResult {
    let selector_text = native_context.read_string_argument(0);
    let (this_object, this_node) = read_this_node(native_context)?;
    let found_items = run_css_query(
        native_context,
        this_node,
        selector_text.get_byte_slice(),
        QueryKind::ClosestMatch,
    )?;
    match found_items.first() {
        Some(found_node) => create_node_value(native_context, *found_node, Some(&this_object)),
        None => Ok(PhpValue::Null),
    }
}
