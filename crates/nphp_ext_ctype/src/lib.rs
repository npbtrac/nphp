//! PHP's `ctype` extension: `ctype_digit()` and the other character class
//! checks, in the C locale.

use nphp_ext_api::{
    DiagnosticLevel, ExtensionModule, NativeContext, NativeHandler, NativeResult, PhpValue,
};

/// The `ctype` extension.
pub static CTYPE_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "ctype",
    extension_version: "8.5.13",
    stub_source: include_str!("ctype.stub.php"),
    function_items: CTYPE_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const CTYPE_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("ctype_alnum", run_ctype_alnum),
    ("ctype_alpha", run_ctype_alpha),
    ("ctype_cntrl", run_ctype_cntrl),
    ("ctype_digit", run_ctype_digit),
    ("ctype_graph", run_ctype_graph),
    ("ctype_lower", run_ctype_lower),
    ("ctype_print", run_ctype_print),
    ("ctype_punct", run_ctype_punct),
    ("ctype_space", run_ctype_space),
    ("ctype_upper", run_ctype_upper),
    ("ctype_xdigit", run_ctype_xdigit),
];

/// Checks every byte of the text against a character class. An int from
/// -128 to 255 is one character (deprecated); another int is its digits;
/// other types are false (deprecated).
fn check_class(native_context: &mut dyn NativeContext, check_byte: fn(u8) -> bool) -> NativeResult {
    let checked_value = native_context.read_argument(0);
    let checked_bytes = match &checked_value {
        PhpValue::String(string_value) => string_value.get_byte_slice().to_vec(),
        other_value => {
            let type_name = match other_value {
                PhpValue::Int(_) => "int".to_string(),
                PhpValue::Float(_) => "float".to_string(),
                PhpValue::Bool(_) => "bool".to_string(),
                PhpValue::Null => "null".to_string(),
                PhpValue::Array(_) => "array".to_string(),
                PhpValue::Object(object_handle) => object_handle.get_display_class_name(),
                _ => "mixed".to_string(),
            };
            let function_name = native_context.get_function_name();
            native_context.report_diagnostic(
                DiagnosticLevel::Deprecated,
                format!("{function_name}(): Argument of type {type_name} will be interpreted as string in the future"),
            );
            match other_value {
                PhpValue::Int(int_value) if (-128..=255).contains(int_value) => {
                    vec![if *int_value < 0 {
                        (*int_value + 256) as u8
                    } else {
                        *int_value as u8
                    }]
                }
                PhpValue::Int(int_value) => int_value.to_string().into_bytes(),
                _ => return Ok(PhpValue::Bool(false)),
            }
        }
    };
    Ok(PhpValue::Bool(
        !checked_bytes.is_empty()
            && checked_bytes
                .iter()
                .all(|checked_byte| check_byte(*checked_byte)),
    ))
}

macro_rules! define_ctype_function {
    ($($function_name:ident => $check_byte:expr),* $(,)?) => {
        $(
            fn $function_name(native_context: &mut dyn NativeContext) -> NativeResult {
                check_class(native_context, $check_byte)
            }
        )*
    };
}

define_ctype_function! {
    run_ctype_alnum => |checked_byte| checked_byte.is_ascii_alphanumeric(),
    run_ctype_alpha => |checked_byte| checked_byte.is_ascii_alphabetic(),
    run_ctype_cntrl => |checked_byte| checked_byte.is_ascii_control(),
    run_ctype_digit => |checked_byte| checked_byte.is_ascii_digit(),
    run_ctype_graph => |checked_byte| checked_byte.is_ascii_graphic(),
    run_ctype_lower => |checked_byte| checked_byte.is_ascii_lowercase(),
    run_ctype_print => |checked_byte| checked_byte.is_ascii_graphic() || checked_byte == b' ',
    run_ctype_punct => |checked_byte| checked_byte.is_ascii_punctuation(),
    run_ctype_space => |checked_byte| matches!(checked_byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c),
    run_ctype_upper => |checked_byte| checked_byte.is_ascii_uppercase(),
    run_ctype_xdigit => |checked_byte| checked_byte.is_ascii_hexdigit(),
}
