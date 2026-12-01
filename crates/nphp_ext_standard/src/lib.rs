//! PHP's `standard` extension: strings, arrays, math, files, variables.
//!
//! The declarations are in `standard.stub.php`, generated from PHP 8.5's
//! reflection (see `tools/generate_extension_stub.php`). Each function
//! listed in [`STANDARD_EXTENSION`] has a Rust handler; the others aren't
//! declared yet. A few functions PHP puts in this extension (`var_dump`,
//! `count`, `ini_get`, `call_user_func`, ...) are run by the engine itself.

use nphp_ext_api::{ExtensionModule, NativeHandler};

mod string_function;

/// The `standard` extension.
pub static STANDARD_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "standard",
    extension_version: "8.5.0",
    stub_source: include_str!("standard.stub.php"),
    function_items: STANDARD_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: &[],
};

const STANDARD_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("strtoupper", string_function::run_strtoupper),
    ("strtolower", string_function::run_strtolower),
    ("str_repeat", string_function::run_str_repeat),
    ("str_contains", string_function::run_str_contains),
    ("str_starts_with", string_function::run_str_starts_with),
    ("str_ends_with", string_function::run_str_ends_with),
];
