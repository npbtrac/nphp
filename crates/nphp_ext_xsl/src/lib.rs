//! PHP's `xsl` extension (`XSLTProcessor`), ported from php-src's
//! `ext/xsl` (PHP 8.5.13) on the vendored libxslt and libexslt
//! (`nphp_libxslt_sys`).
//!
//! Each `XSLTProcessor` carries a [`processor_state::ProcessorPayload`]:
//! the compiled stylesheet, the parameters, the security preferences and
//! the PHP functions a stylesheet may call. Stylesheets and documents are
//! the nodes of DOM and SimpleXML objects, found through `nphp_ext_libxml`;
//! the documents a transformation makes become DOM objects the same way.

use std::rc::Rc;
use std::sync::Once;

use nphp_ext_api::{
    ExtensionModule, NativeClass, NativeHandler, ObjectPayload, PhpValue, make_string_value,
};
use nphp_libxslt_sys as libxslt_sys;

mod php_callback;
mod processor_state;
mod stylesheet_transform;

/// The `xsl` extension.
pub static XSL_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "xsl",
    extension_version: "8.5.13",
    stub_source: include_str!("xsl.stub.php"),
    function_items: &[],
    method_items: XSL_METHOD_ITEMS,
    class_items: &[NativeClass {
        class_name: "XSLTProcessor",
        create_payload: Some(make_processor_payload),
    }],
    constant_items: Some(add_xsl_constants),
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// php-src's `PHP_MINIT_FUNCTION(xsl)`: EXSLT, `php:function()` and the
/// error callback, set up once for the process.
pub(crate) fn initialize_libxslt() {
    static LIBXSLT_INIT: Once = Once::new();
    LIBXSLT_INIT.call_once(|| {
        // SAFETY: plain set-up calls with callbacks that live as long as
        // the program.
        unsafe {
            libxslt_sys::nphp_xslt_initialize(
                Some(php_callback::run_php_function_string),
                Some(php_callback::run_php_function_object),
            );
        }
    });
}

fn make_processor_payload() -> Rc<dyn ObjectPayload> {
    initialize_libxslt();
    Rc::new(processor_state::ProcessorPayload::default())
}

/// The constants whose value is the bundled library's.
fn add_xsl_constants(constant_items: &mut Vec<(String, PhpValue)>) {
    constant_items.push((
        "LIBXSLT_VERSION".to_string(),
        PhpValue::Int(libxslt_sys::LIBXSLT_VERSION_NUMBER),
    ));
    constant_items.push((
        "LIBXSLT_DOTTED_VERSION".to_string(),
        make_string_value(libxslt_sys::LIBXSLT_DOTTED_VERSION_TEXT.as_bytes()),
    ));
    constant_items.push((
        "LIBEXSLT_VERSION".to_string(),
        PhpValue::Int(libxslt_sys::LIBEXSLT_VERSION_NUMBER),
    ));
    constant_items.push((
        "LIBEXSLT_DOTTED_VERSION".to_string(),
        make_string_value(libxslt_sys::LIBEXSLT_DOTTED_VERSION_TEXT.as_bytes()),
    ));
}

const XSL_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    (
        "XSLTProcessor",
        "importStylesheet",
        stylesheet_transform::run_import_stylesheet,
    ),
    (
        "XSLTProcessor",
        "transformToDoc",
        stylesheet_transform::run_transform_to_doc,
    ),
    (
        "XSLTProcessor",
        "transformToUri",
        stylesheet_transform::run_transform_to_uri,
    ),
    (
        "XSLTProcessor",
        "transformToXml",
        stylesheet_transform::run_transform_to_xml,
    ),
    (
        "XSLTProcessor",
        "setParameter",
        processor_state::run_set_parameter,
    ),
    (
        "XSLTProcessor",
        "getParameter",
        processor_state::run_get_parameter,
    ),
    (
        "XSLTProcessor",
        "removeParameter",
        processor_state::run_remove_parameter,
    ),
    (
        "XSLTProcessor",
        "hasExsltSupport",
        processor_state::run_has_exslt_support,
    ),
    (
        "XSLTProcessor",
        "registerPHPFunctions",
        php_callback::run_register_php_functions,
    ),
    (
        "XSLTProcessor",
        "registerPHPFunctionNS",
        php_callback::run_register_php_function_ns,
    ),
    (
        "XSLTProcessor",
        "setProfiling",
        processor_state::run_set_profiling,
    ),
    (
        "XSLTProcessor",
        "setSecurityPrefs",
        processor_state::run_set_security_prefs,
    ),
    (
        "XSLTProcessor",
        "getSecurityPrefs",
        processor_state::run_get_security_prefs,
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_stub_defaults_match_libxslt_limits() {
        let stub_source = include_str!("xsl.stub.php");
        // SAFETY: reads libxslt's own globals, which nothing writes.
        let (max_depth, max_vars) =
            unsafe { (libxslt_sys::xsltMaxDepth, libxslt_sys::xsltMaxVars) };
        assert!(stub_source.contains(&format!("public int $maxTemplateDepth = {max_depth};")));
        assert!(stub_source.contains(&format!("public int $maxTemplateVars = {max_vars};")));
    }
}
