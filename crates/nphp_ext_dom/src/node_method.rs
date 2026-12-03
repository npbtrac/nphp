//! `DOMNode` and the small node classes (being written).

use std::rc::Rc;

use nphp_ext_api::{NativeContext, NativeError, NativeResult, ObjectPayload};

use crate::dom_object::DomPayload;

/// php-src's `dom_objects_store_clone_obj()`.
pub(crate) fn clone_object_payload(_dom_payload: &DomPayload) -> Option<Rc<dyn ObjectPayload>> {
    None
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
    run_implementation_has_feature,
    run_implementation_create_document_type,
    run_implementation_create_document,
    run_node_append_child,
    run_node_c14n,
    run_node_c14n_file,
    run_node_clone_node,
    run_node_get_line_no,
    run_node_get_node_path,
    run_node_has_attributes,
    run_node_has_child_nodes,
    run_node_insert_before,
    run_node_is_default_namespace,
    run_node_is_same_node,
    run_node_is_equal_node,
    run_node_is_supported,
    run_node_lookup_namespace_uri,
    run_node_lookup_prefix,
    run_node_normalize,
    run_node_remove_child,
    run_node_replace_child,
    run_node_contains,
    run_node_get_root_node,
    run_node_compare_document_position,
    run_node_sleep,
    run_node_wakeup,
    run_fragment_construct,
    run_fragment_append_xml,
    run_character_data_append_data,
    run_character_data_substring_data,
    run_character_data_insert_data,
    run_character_data_delete_data,
    run_character_data_replace_data,
    run_attr_construct,
    run_attr_is_id,
    run_text_construct,
    run_text_is_whitespace_in_element_content,
    run_text_split_text,
    run_comment_construct,
    run_cdata_construct,
    run_entity_reference_construct,
    run_processing_instruction_construct,
);
