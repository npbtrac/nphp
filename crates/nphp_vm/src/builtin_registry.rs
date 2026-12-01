//! The built-in constants and functions the VM knows so far.
//!
//! The standard library is roadmap step 3. Until then, only what the
//! language itself and the tests need is here: core constants such as
//! `PHP_EOL` and `PHP_INT_MAX`, and `var_dump()`, which nearly every
//! php-src test uses to show its results.

use nphp_runtime::float_format::format_float;
use nphp_runtime::{ArrayKey, PhpString, PhpValue, RuntimeSetting};

/// The value of a built-in constant, by its exact (case-sensitive) name.
pub fn find_builtin_constant(constant_name: &[u8]) -> Option<PhpValue> {
    Some(match constant_name {
        b"PHP_EOL" => PhpValue::from("\n"),
        b"PHP_INT_MAX" => PhpValue::Int(i64::MAX),
        b"PHP_INT_MIN" => PhpValue::Int(i64::MIN),
        b"PHP_INT_SIZE" => PhpValue::Int(8),
        b"PHP_FLOAT_EPSILON" => PhpValue::Float(f64::EPSILON),
        b"PHP_FLOAT_MAX" => PhpValue::Float(f64::MAX),
        b"PHP_FLOAT_MIN" => PhpValue::Float(f64::MIN_POSITIVE),
        b"PHP_FLOAT_DIG" => PhpValue::Int(15),
        b"NAN" => PhpValue::Float(f64::NAN),
        b"INF" => PhpValue::Float(f64::INFINITY),
        b"PHP_MAJOR_VERSION" => PhpValue::Int(8),
        b"PHP_MINOR_VERSION" => PhpValue::Int(5),
        b"PHP_OS" | b"PHP_OS_FAMILY" => PhpValue::from(if cfg!(target_os = "macos") {
            "Darwin"
        } else if cfg!(target_os = "windows") {
            "Windows"
        } else {
            "Linux"
        }),
        b"E_ERROR" => PhpValue::Int(1),
        b"E_WARNING" => PhpValue::Int(2),
        b"E_PARSE" => PhpValue::Int(4),
        b"E_NOTICE" => PhpValue::Int(8),
        b"E_CORE_ERROR" => PhpValue::Int(16),
        b"E_CORE_WARNING" => PhpValue::Int(32),
        b"E_COMPILE_ERROR" => PhpValue::Int(64),
        b"E_COMPILE_WARNING" => PhpValue::Int(128),
        b"E_USER_ERROR" => PhpValue::Int(256),
        b"E_USER_WARNING" => PhpValue::Int(512),
        b"E_USER_NOTICE" => PhpValue::Int(1024),
        b"E_RECOVERABLE_ERROR" => PhpValue::Int(4096),
        b"E_DEPRECATED" => PhpValue::Int(8192),
        b"E_USER_DEPRECATED" => PhpValue::Int(16384),
        b"E_ALL" => PhpValue::Int(30719),
        _ => return None,
    })
}

/// The built-in functions, by lowercase name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinFunction {
    VarDump,
}

pub fn find_builtin_function(lower_name: &[u8]) -> Option<BuiltinFunction> {
    match lower_name {
        b"var_dump" => Some(BuiltinFunction::VarDump),
        _ => None,
    }
}

/// `var_dump()` output for one value, with a final newline.
pub fn format_var_dump(php_value: &PhpValue, runtime_setting: &RuntimeSetting) -> Vec<u8> {
    let mut output_byte_items = Vec::new();
    append_var_dump(php_value, runtime_setting, 0, &mut output_byte_items);
    output_byte_items
}

fn append_var_dump(
    php_value: &PhpValue,
    runtime_setting: &RuntimeSetting,
    indent_width: usize,
    output_byte_items: &mut Vec<u8>,
) {
    let indent_text = " ".repeat(indent_width);
    output_byte_items.extend_from_slice(indent_text.as_bytes());
    match php_value {
        PhpValue::Null => output_byte_items.extend_from_slice(b"NULL\n"),
        PhpValue::Bool(bool_value) => {
            output_byte_items.extend_from_slice(format!("bool({bool_value})\n").as_bytes())
        }
        PhpValue::Int(int_value) => {
            output_byte_items.extend_from_slice(format!("int({int_value})\n").as_bytes())
        }
        PhpValue::Float(float_value) => output_byte_items.extend_from_slice(
            format!(
                "float({})\n",
                format_float(*float_value, runtime_setting.serialize_precision)
            )
            .as_bytes(),
        ),
        PhpValue::String(string_value) => append_dumped_string(string_value, output_byte_items),
        PhpValue::Array(array_value) => {
            output_byte_items
                .extend_from_slice(format!("array({}) {{\n", array_value.get_length()).as_bytes());
            for (array_key, element_value) in array_value.iterate_entry_items() {
                output_byte_items.extend_from_slice(indent_text.as_bytes());
                match array_key {
                    ArrayKey::Int(int_key) => {
                        output_byte_items.extend_from_slice(format!("  [{int_key}]=>\n").as_bytes())
                    }
                    ArrayKey::String(string_key) => {
                        output_byte_items.extend_from_slice(b"  [\"");
                        output_byte_items.extend_from_slice(string_key.get_byte_slice());
                        output_byte_items.extend_from_slice(b"\"]=>\n");
                    }
                }
                append_var_dump(
                    &element_value.resolve_reference(),
                    runtime_setting,
                    indent_width + 2,
                    output_byte_items,
                );
            }
            output_byte_items.extend_from_slice(indent_text.as_bytes());
            output_byte_items.extend_from_slice(b"}\n");
        }
        PhpValue::Object(object_handle) => output_byte_items.extend_from_slice(
            format!(
                "object({})#{} (0) {{\n{indent_text}}}\n",
                object_handle.get_class_name().convert_to_lossy_text(),
                object_handle.get_object_id()
            )
            .as_bytes(),
        ),
        PhpValue::Reference(php_reference) => {
            output_byte_items.truncate(output_byte_items.len() - indent_width);
            append_var_dump(
                &php_reference.get_value(),
                runtime_setting,
                indent_width,
                output_byte_items,
            );
        }
    }
}

fn append_dumped_string(string_value: &PhpString, output_byte_items: &mut Vec<u8>) {
    output_byte_items
        .extend_from_slice(format!("string({}) \"", string_value.get_length()).as_bytes());
    output_byte_items.extend_from_slice(string_value.get_byte_slice());
    output_byte_items.extend_from_slice(b"\"\n");
}
