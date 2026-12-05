//! `request_parse_body()` (php-src's `ext/standard/http.c`): the body of
//! a request that isn't a POST (PUT, PATCH, DELETE, ...) read as PHP reads
//! a POST's into `$_POST` and `$_FILES`. Symfony's
//! `Request::createFromGlobals()` calls it, so Laravel's PUT and DELETE
//! routes need it.

use nphp_ext_api::ini_syntax::parse_quantity_with_error;
use nphp_ext_api::php_stream::describe_value_name;
use nphp_ext_api::sapi_request::{
    MultipartLimit, SapiState, VariableRegistration, format_nesting_warning, parse_form_data,
    read_boundary_parameter, read_multipart_form, save_uploaded_file,
};
use nphp_ext_api::{
    ArrayKey, DiagnosticLevel, NativeContext, NativeContextShortcut, NativeError, NativeResult,
    PhpArray, PhpValue,
};

/// The class of the errors `request_parse_body()` throws.
const EXCEPTION_CLASS_NAME: &str = "RequestParseBodyException";

/// The limits `$options` may change, each in place of its INI setting.
#[derive(Default)]
struct BodyLimitOption {
    max_file_uploads: Option<i64>,
    max_input_vars: Option<i64>,
    max_multipart_body_parts: Option<i64>,
    post_max_size: Option<i64>,
    upload_max_filesize: Option<i64>,
}

/// php-src warns of a variable nested deeper than
/// `max_input_nesting_level` only when errors aren't displayed.
fn report_nesting_warning(
    native_context: &mut dyn NativeContext,
    nesting_exceeded_count: usize,
    variable_registration: &VariableRegistration,
) {
    if nesting_exceeded_count == 0 || read_flag_setting(native_context, "display_errors") {
        return;
    }
    for _ in 0..nesting_exceeded_count {
        native_context.report_warning(&format_nesting_warning(
            variable_registration.max_nesting_level,
        ));
    }
}

/// `request_parse_body(?array $options = null): array`: `[$post, $files]`.
pub fn run_request_parse_body(native_context: &mut dyn NativeContext) -> NativeResult {
    let limit_option = match native_context.read_argument(0).resolve_reference() {
        PhpValue::Array(option_array) => read_limit_option(native_context, &option_array)?,
        _ => BodyLimitOption::default(),
    };
    let sapi_state = native_context
        .get_extension_state()
        .get_state::<SapiState>()
        .clone();
    let sapi_request = sapi_state.sapi_request.clone();
    let content_type = &sapi_request.content_type;
    if content_type.is_empty() {
        return Err(NativeError::create_throw(
            EXCEPTION_CLASS_NAME,
            "Request does not provide a content type",
        ));
    }
    // php-src's `sapi_get_post_entry()`: the type before its parameters.
    let mime_end = content_type
        .iter()
        .position(|type_byte| matches!(type_byte, b';' | b',' | b' '))
        .unwrap_or(content_type.len());
    let mime_type = content_type[..mime_end].to_ascii_lowercase();
    let post_max_size = limit_option
        .post_max_size
        .unwrap_or_else(|| read_quantity_setting(native_context, "post_max_size", 8 << 20));
    let max_input_vars = limit_option
        .max_input_vars
        .unwrap_or_else(|| read_quantity_setting(native_context, "max_input_vars", 1000));
    let body_bytes = &sapi_request.request_body;
    let body_size = body_bytes.len() as i64;
    let size_message = format!(
        "POST Content-Length of {body_size} bytes exceeds the limit of {post_max_size} bytes"
    );
    let variable_registration = VariableRegistration {
        max_nesting_level: read_quantity_setting(native_context, "max_input_nesting_level", 64)
            .max(0) as usize,
        is_keeping_first: false,
    };
    let mut post_array = PhpArray::create_empty();
    let mut files_array = PhpArray::create_empty();
    match mime_type.as_slice() {
        b"application/x-www-form-urlencoded" => {
            // The reader warns and leaves the body out; the handler then
            // finds nothing (php-src's `sapi_read_standard_form_data()`).
            if post_max_size > 0 && body_size > post_max_size {
                native_context.report_warning(&size_message);
            } else {
                let parse_outcome = parse_form_data(
                    &mut post_array,
                    body_bytes,
                    b"&",
                    max_input_vars.max(0) as usize,
                    true,
                    &variable_registration,
                );
                report_nesting_warning(
                    native_context,
                    parse_outcome.nesting_exceeded_count,
                    &variable_registration,
                );
                if parse_outcome.is_over_limit {
                    native_context.report_warning(&format!(
                        "Input variables exceeded {max_input_vars}. To increase the limit change max_input_vars in php.ini."
                    ));
                }
            }
        }
        b"multipart/form-data" => {
            if post_max_size > 0 && body_size > post_max_size {
                return Err(NativeError::create_throw(
                    EXCEPTION_CLASS_NAME,
                    size_message,
                ));
            }
            let boundary_bytes =
                read_boundary_parameter(content_type).map_err(|error_message| {
                    NativeError::create_throw(EXCEPTION_CLASS_NAME, error_message)
                })?;
            let upload_dir = sapi_request
                .upload_dir
                .clone()
                .unwrap_or_else(|| std::env::temp_dir().as_os_str().as_encoded_bytes().to_vec());
            let multipart_limit = MultipartLimit {
                is_upload_on: read_flag_setting(native_context, "file_uploads"),
                upload_max_filesize: limit_option.upload_max_filesize.unwrap_or_else(|| {
                    read_quantity_setting(native_context, "upload_max_filesize", 2 << 20)
                }),
                max_file_uploads: limit_option.max_file_uploads.unwrap_or_else(|| {
                    read_quantity_setting(native_context, "max_file_uploads", 20)
                }),
                max_multipart_body_parts: limit_option.max_multipart_body_parts.unwrap_or_else(
                    || read_quantity_setting(native_context, "max_multipart_body_parts", -1),
                ),
                max_input_vars,
                variable_registration,
            };
            let multipart_form = read_multipart_form(
                &mut post_array,
                body_bytes,
                &boundary_bytes,
                &multipart_limit,
                true,
            );
            report_nesting_warning(
                native_context,
                multipart_form.nesting_exceeded_count,
                &variable_registration,
            );
            if let Some(error_message) = multipart_form.warning_items.into_iter().next() {
                return Err(NativeError::create_throw(
                    EXCEPTION_CLASS_NAME,
                    error_message,
                ));
            }
            let file_access = native_context.get_file_access();
            for (uploaded_file, error_code) in multipart_form.uploaded_items {
                save_uploaded_file(
                    &mut files_array,
                    uploaded_file,
                    error_code,
                    upload_dir.clone(),
                    file_access.as_ref(),
                    &sapi_state.sapi_response,
                );
            }
        }
        _ => {
            return Err(NativeError::create_throw(
                EXCEPTION_CLASS_NAME,
                format!(
                    "Content-Type \"{}\" is not supported",
                    String::from_utf8_lossy(content_type)
                ),
            ));
        }
    }
    Ok(PhpValue::Array(PhpArray::create_list(vec![
        PhpValue::Array(post_array),
        PhpValue::Array(files_array),
    ])))
}

/// php-src's `cache_request_parse_body_options()`: each key names a limit
/// (any case), each value is a quantity string ("8M") or an int.
fn read_limit_option(
    native_context: &mut dyn NativeContext,
    option_array: &PhpArray,
) -> Result<BodyLimitOption, NativeError> {
    let mut limit_option = BodyLimitOption::default();
    for (option_key, option_value) in option_array.iterate_entry_items() {
        let ArrayKey::String(option_name) = option_key else {
            return Err(NativeError::create_value_error(
                "Invalid integer key in $options argument",
            ));
        };
        if option_name.get_byte_slice().is_empty() {
            return Err(NativeError::create_value_error(
                "Invalid empty string key in $options argument",
            ));
        }
        let lower_name = option_name.get_byte_slice().to_ascii_lowercase();
        let option_slot = match lower_name.as_slice() {
            b"max_file_uploads" => &mut limit_option.max_file_uploads,
            b"max_input_vars" => &mut limit_option.max_input_vars,
            b"max_multipart_body_parts" => &mut limit_option.max_multipart_body_parts,
            b"post_max_size" => &mut limit_option.post_max_size,
            b"upload_max_filesize" => &mut limit_option.upload_max_filesize,
            _ => {
                return Err(NativeError::create_value_error(format!(
                    "Invalid key \"{}\" in $options argument",
                    option_name.convert_to_lossy_text()
                )));
            }
        };
        *option_slot = Some(match option_value.resolve_reference() {
            PhpValue::String(quantity_text) => {
                let (quantity_value, quantity_error) =
                    parse_quantity_with_error(quantity_text.get_byte_slice(), false);
                if let Some(error_message) = quantity_error {
                    // zend_error(), without the function's name.
                    native_context.report_diagnostic(DiagnosticLevel::Warning, error_message);
                }
                quantity_value
            }
            PhpValue::Int(int_value) => int_value,
            other_value => {
                return Err(NativeError::create_value_error(format!(
                    "Invalid {} value in $options argument",
                    describe_value_name(&other_value)
                )));
            }
        });
    }
    Ok(limit_option)
}

/// An INI quantity setting (`8M`), or `default_value` when it isn't set.
fn read_quantity_setting(
    native_context: &dyn NativeContext,
    setting_name: &str,
    default_value: i64,
) -> i64 {
    native_context
        .read_ini_value(setting_name)
        .map_or(default_value, |setting_text| {
            parse_quantity_with_error(setting_text.get_byte_slice(), false).0
        })
}

/// An INI on/off setting; on when it isn't set.
fn read_flag_setting(native_context: &dyn NativeContext, setting_name: &str) -> bool {
    native_context
        .read_ini_value(setting_name)
        .is_none_or(|setting_text| {
            !matches!(
                setting_text
                    .convert_to_lossy_text()
                    .trim()
                    .to_ascii_lowercase()
                    .as_str(),
                "0" | "" | "off" | "no" | "false" | "none"
            )
        })
}
