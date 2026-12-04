//! `CURLFile`, `curl_file_create()` and `CURLStringFile`, ported from
//! php-src's `curl_file.c`: plain objects whose properties say what
//! `CURLOPT_POSTFIELDS` uploads (`post_field`).

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, ObjectHandle, PhpString,
    PhpValue,
};

/// `CURLFile::__construct()`.
pub(crate) fn run_curl_file_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(this_object) = native_context.get_this_object() else {
        return Ok(PhpValue::Null);
    };
    fill_curl_file(native_context, &this_object)?;
    Ok(PhpValue::Null)
}

/// `curl_file_create()`: a new `CURLFile`, filled as its constructor
/// does (without calling a subclass's).
pub(crate) fn run_curl_file_create(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_object = native_context.create_bare_object("CURLFile")?;
    fill_curl_file(native_context, &file_object)?;
    Ok(PhpValue::Object(file_object))
}

/// php-src's `curlfile_ctor()`.
fn fill_curl_file(
    native_context: &mut dyn NativeContext,
    file_object: &ObjectHandle,
) -> Result<(), NativeError> {
    let file_name = native_context.read_string_argument(0);
    if file_name.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "filename",
            "must not contain any null bytes",
        ));
    }
    file_object.write_property(PhpString::from("name"), PhpValue::String(file_name));
    if let Some(mime_type) = native_context.read_optional_string_argument(1) {
        file_object.write_property(PhpString::from("mime"), PhpValue::String(mime_type));
    }
    if let Some(posted_name) = native_context.read_optional_string_argument(2) {
        file_object.write_property(PhpString::from("postname"), PhpValue::String(posted_name));
    }
    Ok(())
}

fn read_this_property(native_context: &mut dyn NativeContext, property_name: &str) -> NativeResult {
    Ok(native_context
        .get_this_object()
        .and_then(|this_object| this_object.read_property(&PhpString::from(property_name)))
        .map(|property_value| property_value.resolve_reference())
        .unwrap_or(PhpValue::Null))
}

fn write_this_property(
    native_context: &mut dyn NativeContext,
    property_name: &str,
) -> NativeResult {
    let new_value = native_context.read_string_argument(0);
    if let Some(this_object) = native_context.get_this_object() {
        this_object.write_property(PhpString::from(property_name), PhpValue::String(new_value));
    }
    Ok(PhpValue::Null)
}

/// `CURLFile::getFilename()`.
pub(crate) fn run_get_filename(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_property(native_context, "name")
}

/// `CURLFile::getMimeType()`.
pub(crate) fn run_get_mime_type(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_property(native_context, "mime")
}

/// `CURLFile::getPostFilename()`.
pub(crate) fn run_get_post_filename(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_property(native_context, "postname")
}

/// `CURLFile::setMimeType()`.
pub(crate) fn run_set_mime_type(native_context: &mut dyn NativeContext) -> NativeResult {
    write_this_property(native_context, "mime")
}

/// `CURLFile::setPostFilename()`.
pub(crate) fn run_set_post_filename(native_context: &mut dyn NativeContext) -> NativeResult {
    write_this_property(native_context, "postname")
}

/// `CURLStringFile::__construct()`.
pub(crate) fn run_curl_string_file_construct(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let Some(this_object) = native_context.get_this_object() else {
        return Ok(PhpValue::Null);
    };
    let data_bytes = native_context.read_string_argument(0);
    let posted_name = native_context.read_string_argument(1);
    let mime_type = native_context.read_string_argument(2);
    this_object.write_property(PhpString::from("data"), PhpValue::String(data_bytes));
    this_object.write_property(PhpString::from("postname"), PhpValue::String(posted_name));
    this_object.write_property(PhpString::from("mime"), PhpValue::String(mime_type));
    Ok(PhpValue::Null)
}
