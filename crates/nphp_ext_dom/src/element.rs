//! `DOMElement`, ported from php-src's `element.c` (legacy DOM paths).

use nphp_ext_api::{NativeContext, NativeError, NativeResult};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::xmlAttr;

use crate::dom_object::DomObject;
use crate::property_handler::mark_ids_modified;

/// php-src's `php_set_attribute_id()`.
pub(crate) fn set_attribute_id(
    dom_object: &DomObject,
    attribute_pointer: *mut xmlAttr,
    is_id: bool,
) {
    // SAFETY: a live attribute.
    unsafe {
        if is_id && (*attribute_pointer).atype != libxml2_sys::XML_ATTRIBUTE_ID {
            (*attribute_pointer).atype = libxml2_sys::XML_ATTRIBUTE_ID;
        } else if !is_id && (*attribute_pointer).atype == libxml2_sys::XML_ATTRIBUTE_ID {
            libxml2_sys::xmlRemoveID((*attribute_pointer).doc, attribute_pointer);
            (*attribute_pointer).atype = 0;
        }
    }
    mark_ids_modified(dom_object);
}

fn report_unfinished(native_context: &mut dyn NativeContext) -> NativeResult {
    Err(NativeError::create_throw(
        "Error",
        format!(
            "nphp: not supported yet: {}()",
            native_context.get_function_name()
        ),
    ))
}

macro_rules! define_unfinished_handlers {
    ($($handler_name:ident),* $(,)?) => {
        $(
            pub(crate) fn $handler_name(native_context: &mut dyn NativeContext) -> NativeResult {
                report_unfinished(native_context)
            }
        )*
    };
}

define_unfinished_handlers!(
    run_element_construct,
    run_element_get_attribute,
    run_element_get_attribute_names,
    run_element_get_attribute_ns,
    run_element_get_attribute_node,
    run_element_get_attribute_node_ns,
    run_element_has_attribute,
    run_element_has_attribute_ns,
    run_element_remove_attribute,
    run_element_remove_attribute_ns,
    run_element_remove_attribute_node,
    run_element_set_attribute,
    run_element_set_attribute_ns,
    run_element_set_attribute_node,
    run_element_set_attribute_node_ns,
    run_element_set_id_attribute,
    run_element_set_id_attribute_ns,
    run_element_set_id_attribute_node,
    run_element_toggle_attribute,
    run_element_insert_adjacent_element,
    run_element_insert_adjacent_text,
);
