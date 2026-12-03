//! `DOMXPath`, ported from php-src's `xpath.c` and `xpath_callbacks.c`.

use nphp_ext_api::{NativeContext, NativeError, NativeResult, PhpValue};

use crate::dom_object::DomObject;

/// php-src's `dom_xpath_object`: the XPath context and the PHP functions
/// registered on it.
#[derive(Default)]
pub(crate) struct XPathState {
    pub register_node_namespaces: bool,
}

impl XPathState {
    pub(crate) fn take_owned_values(&mut self) -> Vec<PhpValue> {
        Vec::new()
    }
}

/// The `document` property.
pub(crate) fn read_xpath_document(
    native_context: &mut dyn NativeContext,
    _dom_object: &DomObject,
) -> NativeResult {
    report_unfinished(native_context)
}

/// The `registerNodeNamespaces` property.
pub(crate) fn read_register_node_namespaces(
    _native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
) -> NativeResult {
    Ok(PhpValue::Bool(
        dom_object
            .read_payload()
            .xpath_state
            .borrow()
            .as_ref()
            .is_some_and(|xpath_state| xpath_state.register_node_namespaces),
    ))
}

pub(crate) fn write_register_node_namespaces(
    _native_context: &mut dyn NativeContext,
    dom_object: &DomObject,
    new_value: PhpValue,
) -> Result<(), NativeError> {
    if let Some(xpath_state) = &mut *dom_object.read_payload().xpath_state.borrow_mut() {
        xpath_state.register_node_namespaces = matches!(new_value, PhpValue::Bool(true));
    }
    Ok(())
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
    run_xpath_construct,
    run_xpath_evaluate,
    run_xpath_query,
    run_xpath_register_namespace,
    run_xpath_register_php_functions,
    run_xpath_register_php_function_ns,
    run_xpath_quote,
);
