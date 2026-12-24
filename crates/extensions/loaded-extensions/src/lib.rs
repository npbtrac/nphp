//! `get_loaded_extensions`, `extension_loaded` and `get_extension_funcs`:
//! functions of PHP's core, written as an extension's are
//! (dev-docs/10-extensions.md), so that only the programs that name them
//! carry them.

#![no_std]
#![forbid(unsafe_code)]

use nphp_extension::{
    DefaultValue, Extension, FunctionCall, FunctionDescription, FunctionResult, GivenValue,
    LoadedExtension, ParameterDescription, ValueType,
};

/// What nphp finds here.
pub struct ExtensionEntry;

impl Extension for ExtensionEntry {
    type RequestState = ();
    const EXTENSION_NAME: &'static str = "Core";
    const FUNCTION_ITEMS: &'static [FunctionDescription<()>] = &[
        FunctionDescription {
            function_name: "get_loaded_extensions",
            parameter_items: &[ParameterDescription {
                parameter_name: "zend_extensions",
                parameter_type: ValueType::BOOLEAN_TYPE,
                default_value: DefaultValue::BooleanValue(false),
            }],
            returned_type: ValueType::ARRAY_TYPE,
            calls_script: false,
            function_body: list_extension_names,
        },
        FunctionDescription {
            function_name: "extension_loaded",
            parameter_items: &[EXTENSION_PARAMETER],
            returned_type: ValueType::BOOLEAN_TYPE,
            calls_script: false,
            function_body: check_extension_loaded,
        },
        FunctionDescription {
            function_name: "get_extension_funcs",
            parameter_items: &[EXTENSION_PARAMETER],
            returned_type: ValueType::ARRAY_TYPE.join_type(ValueType::FALSE_TYPE),
            calls_script: false,
            function_body: list_extension_functions,
        },
    ];
}

const EXTENSION_PARAMETER: ParameterDescription = ParameterDescription {
    parameter_name: "extension",
    parameter_type: ValueType::TEXT_TYPE,
    default_value: DefaultValue::RequiredArgument,
};

/// `get_loaded_extensions($zend_extensions)`: with `true` PHP's debuggers
/// and caches, of which nphp has none.
fn list_extension_names(function_call: &mut FunctionCall<'_, ()>) -> FunctionResult {
    let extension_items = if function_call.read_boolean(0) {
        &[]
    } else {
        function_call.list_extensions()
    };
    let mut name_list = function_call.create_array(extension_items.len())?;
    for loaded_extension in extension_items {
        let name_text = function_call.create_text(loaded_extension.extension_name.as_bytes())?;
        function_call.append_item(&mut name_list, name_text)?;
    }
    Ok(name_list.into())
}

/// `extension_loaded($extension)`: in any case.
fn check_extension_loaded(function_call: &mut FunctionCall<'_, ()>) -> FunctionResult {
    let is_loaded = find_extension(function_call, function_call.read_text(0)).is_some();
    Ok(is_loaded.into())
}

/// `get_extension_funcs($extension)`: `false` for an extension there
/// isn't, and for one with no function. The core has a second name here,
/// `zend`, which `extension_loaded` doesn't know.
fn list_extension_functions(function_call: &mut FunctionCall<'_, ()>) -> FunctionResult {
    let given_name = function_call.read_text(0);
    let extension_name = if given_name.eq_ignore_ascii_case(b"zend") {
        b"Core"
    } else {
        given_name
    };
    let Some(loaded_extension) = find_extension(function_call, extension_name) else {
        return Ok(GivenValue::BooleanValue(false));
    };
    if loaded_extension.function_names.is_empty() {
        return Ok(GivenValue::BooleanValue(false));
    }
    let mut name_list = function_call.create_array(loaded_extension.function_names.len())?;
    for function_name in loaded_extension.function_names {
        let name_text = function_call.create_text(function_name.as_bytes())?;
        function_call.append_item(&mut name_list, name_text)?;
    }
    Ok(name_list.into())
}

/// The extension of this name, in any case.
fn find_extension(
    function_call: &FunctionCall<'_, ()>,
    extension_name: &[u8],
) -> Option<&'static LoadedExtension> {
    function_call
        .list_extensions()
        .iter()
        .find(|loaded_extension| {
            loaded_extension
                .extension_name
                .as_bytes()
                .eq_ignore_ascii_case(extension_name)
        })
}
