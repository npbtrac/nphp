//! The ParentNode and ChildNode methods every class shares (`append()`,
//! `prepend()`, `replaceChildren()`, `remove()`, `before()`, `after()`,
//! `replaceWith()`), as php-src's `element.c`, `document.c`,
//! `documentfragment.c` and `characterdata.c` call `parentnode/tree.c`.

use nphp_ext_api::{NativeContext, NativeResult, PhpValue};

use crate::dom_object::read_this_node;
use crate::tree_edit::{
    ParentContext, append_node_items, insert_items_after, insert_items_before, prepend_node_items,
    read_node_arguments, remove_child_node, replace_children_items, replace_with_items,
};

fn read_parent_context(
    native_context: &mut dyn NativeContext,
) -> Result<ParentContext, nphp_ext_api::NativeError> {
    let (this_object, this_node) = read_this_node(native_context)?;
    Ok(ParentContext {
        this_object,
        this_node,
    })
}

pub(crate) fn run_parent_append(native_context: &mut dyn NativeContext) -> NativeResult {
    let parent_context = read_parent_context(native_context)?;
    let node_items = read_node_arguments(native_context, 0)?;
    append_node_items(native_context, &parent_context, &node_items)?;
    Ok(PhpValue::Null)
}

pub(crate) fn run_parent_prepend(native_context: &mut dyn NativeContext) -> NativeResult {
    let parent_context = read_parent_context(native_context)?;
    let node_items = read_node_arguments(native_context, 0)?;
    prepend_node_items(native_context, &parent_context, &node_items)?;
    Ok(PhpValue::Null)
}

pub(crate) fn run_parent_replace_children(native_context: &mut dyn NativeContext) -> NativeResult {
    let parent_context = read_parent_context(native_context)?;
    let node_items = read_node_arguments(native_context, 0)?;
    replace_children_items(native_context, &parent_context, &node_items)?;
    Ok(PhpValue::Null)
}

pub(crate) fn run_child_remove(native_context: &mut dyn NativeContext) -> NativeResult {
    let parent_context = read_parent_context(native_context)?;
    remove_child_node(native_context, &parent_context)?;
    Ok(PhpValue::Null)
}

pub(crate) fn run_child_before(native_context: &mut dyn NativeContext) -> NativeResult {
    let parent_context = read_parent_context(native_context)?;
    let node_items = read_node_arguments(native_context, 0)?;
    insert_items_before(native_context, &parent_context, &node_items)?;
    Ok(PhpValue::Null)
}

pub(crate) fn run_child_after(native_context: &mut dyn NativeContext) -> NativeResult {
    let parent_context = read_parent_context(native_context)?;
    let node_items = read_node_arguments(native_context, 0)?;
    insert_items_after(native_context, &parent_context, &node_items)?;
    Ok(PhpValue::Null)
}

pub(crate) fn run_child_replace_with(native_context: &mut dyn NativeContext) -> NativeResult {
    let parent_context = read_parent_context(native_context)?;
    let node_items = read_node_arguments(native_context, 0)?;
    replace_with_items(native_context, &parent_context, &node_items)?;
    Ok(PhpValue::Null)
}
