//! `CURLOPT_POSTFIELDS` with an array: a multipart/form-data body, as
//! php-src's `build_mime_structure_from_hash()` builds it on libcurl's MIME
//! API. A `CURLFile` part reads its file through a PHP stream while the
//! transfer runs (`read_file_part`, php-src's `read_cb`), a
//! `CURLStringFile` part is its string, and any other value is a field.

use std::ffi::{CString, c_char, c_int, c_void};

use nphp_curl_sys as curl_sys;
use nphp_ext_api::php_stream::{self, PhpStream, StreamOpenFlag};
use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, PhpArray, PhpString, PhpValue,
    ResourceHandle,
};

use crate::callback_context::run_in_context;
use crate::easy_handle::EasyPayload;

/// What a `CURLFile` part's callbacks read (php-src's `mime_data_cb_arg`):
/// the file, opened when the part is built or on the first read.
pub(crate) struct FilePartSource {
    file_name: Vec<u8>,
    stream_resource: Option<ResourceHandle>,
}

/// A C string of the bytes up to the first NUL, as C code reads a PHP
/// string.
pub(crate) fn make_c_string(source_bytes: &[u8]) -> CString {
    let end_index = source_bytes
        .iter()
        .position(|&source_byte| source_byte == 0)
        .unwrap_or(source_bytes.len());
    CString::new(&source_bytes[..end_index]).unwrap_or_default()
}

fn convert_key_to_bytes(array_key: &ArrayKey) -> Vec<u8> {
    match array_key {
        ArrayKey::Int(int_key) => int_key.to_string().into_bytes(),
        ArrayKey::String(string_key) => string_key.get_byte_slice().to_vec(),
    }
}

/// php-src's `add_simple_field()`.
fn add_simple_field(
    native_context: &mut dyn NativeContext,
    mime_pointer: *mut curl_sys::curl_mime,
    key_bytes: &[u8],
    field_value: &PhpValue,
) -> Result<c_int, NativeError> {
    let field_text = native_context.convert_to_string(&field_value.resolve_reference())?;
    // SAFETY: the MIME structure is alive; the strings are copied by libcurl.
    unsafe {
        let part_pointer = curl_sys::curl_mime_addpart(mime_pointer);
        if part_pointer.is_null() {
            return Ok(curl_sys::CURLE_OUT_OF_MEMORY);
        }
        let name_text = make_c_string(key_bytes);
        let mut form_error = curl_sys::curl_mime_name(part_pointer, name_text.as_ptr());
        if form_error == curl_sys::CURLE_OK {
            let field_bytes = field_text.get_byte_slice();
            form_error = curl_sys::curl_mime_data(
                part_pointer,
                field_bytes.as_ptr().cast::<c_char>(),
                field_bytes.len(),
            );
        }
        Ok(form_error)
    }
}

fn read_string_property(object_value: &PhpValue, property_name: &str) -> Option<PhpString> {
    let PhpValue::Object(object_handle) = object_value else {
        return None;
    };
    match object_handle
        .read_property(&PhpString::from(property_name))
        .map(|property_value| property_value.resolve_reference())
    {
        Some(PhpValue::String(string_value)) => Some(string_value),
        _ => None,
    }
}

/// php-src's `build_mime_structure_from_hash()`: sets `CURLOPT_MIMEPOST`;
/// false when libcurl refused a part (its error is the handle's).
pub(crate) fn build_mime_post(
    native_context: &mut dyn NativeContext,
    easy_payload: &EasyPayload,
    post_value: &PhpValue,
    post_array: &PhpArray,
) -> Result<bool, NativeError> {
    let curl_easy = easy_payload.get_curl_easy();
    let mut mime_pointer = std::ptr::null_mut();
    if post_array.get_length() > 0 {
        // SAFETY: the easy handle is alive.
        mime_pointer = unsafe { curl_sys::curl_mime_init(curl_easy) };
        if mime_pointer.is_null() {
            return Ok(false);
        }
    }
    let free_mime = |mime_pointer: *mut curl_sys::curl_mime| {
        // SAFETY: a MIME structure that was never given to libcurl.
        unsafe { curl_sys::curl_mime_free(mime_pointer) };
    };
    let mut curl_error = curl_sys::CURLE_OK;
    for (array_key, entry_value) in post_array.iterate_entry_items() {
        let key_bytes = convert_key_to_bytes(&array_key);
        let entry_value = entry_value.resolve_reference();
        let is_object_of =
            |native_context: &mut dyn NativeContext, class_name: &str| match &entry_value {
                PhpValue::Object(object_handle) => {
                    native_context.is_instance_of(object_handle, class_name)
                }
                _ => false,
            };
        if is_object_of(native_context, "CURLFile") {
            let Some(file_name) = read_string_property(&entry_value, "name") else {
                native_context.report_warning(&format!(
                    "Invalid filename for key {}",
                    String::from_utf8_lossy(&key_bytes)
                ));
                continue;
            };
            let mime_type = read_string_property(&entry_value, "mime")
                .filter(|mime_type| !mime_type.get_byte_slice().is_empty());
            let posted_name = read_string_property(&entry_value, "postname")
                .filter(|posted_name| !posted_name.get_byte_slice().is_empty());
            easy_payload.set_post_fields(post_value.clone());
            let opened_stream = php_stream::open_stream(
                native_context,
                file_name.get_byte_slice(),
                b"rb",
                StreamOpenFlag::default(),
                None,
            )
            .ok()
            .flatten();
            let mut file_size: i64 = -1;
            let has_stream = opened_stream.is_some();
            if let Some(stream_resource) = &opened_stream
                && let Some(php_stream) = PhpStream::find_resource_stream(stream_resource)
                && !php_stream.has_stream_filters()
                && let Some(file_metadata) = php_stream.read_metadata(native_context)
            {
                file_size = file_metadata.file_size as i64;
            }
            let part_source = Box::new(FilePartSource {
                file_name: file_name.get_byte_slice().to_vec(),
                stream_resource: opened_stream,
            });
            // SAFETY: the MIME structure is alive. The source box is kept
            // in the handle's free list, which outlives the structure.
            unsafe {
                let part_pointer = curl_sys::curl_mime_addpart(mime_pointer);
                if part_pointer.is_null() {
                    free_mime(mime_pointer);
                    return Ok(false);
                }
                let source_pointer = easy_payload.keep_file_part_source(part_source);
                let name_text = make_c_string(&key_bytes);
                let shown_name =
                    make_c_string(posted_name.as_ref().unwrap_or(&file_name).get_byte_slice());
                let type_text = make_c_string(
                    mime_type
                        .as_ref()
                        .map_or(&b"application/octet-stream"[..], |mime_type| {
                            mime_type.get_byte_slice()
                        }),
                );
                let mut form_error = curl_sys::curl_mime_name(part_pointer, name_text.as_ptr());
                if form_error == curl_sys::CURLE_OK {
                    form_error = curl_sys::curl_mime_data_cb(
                        part_pointer,
                        file_size,
                        Some(read_file_part),
                        if has_stream {
                            Some(seek_file_part)
                        } else {
                            None
                        },
                        Some(free_file_part),
                        source_pointer.cast(),
                    );
                }
                if form_error == curl_sys::CURLE_OK {
                    form_error = curl_sys::curl_mime_filename(part_pointer, shown_name.as_ptr());
                }
                if form_error == curl_sys::CURLE_OK {
                    form_error = curl_sys::curl_mime_type(part_pointer, type_text.as_ptr());
                }
                if form_error != curl_sys::CURLE_OK {
                    curl_error = form_error;
                }
            }
            continue;
        }
        if is_object_of(native_context, "CURLStringFile") {
            let posted_name = read_string_property(&entry_value, "postname").unwrap_or_default();
            let mime_type = read_string_property(&entry_value, "mime").unwrap_or_default();
            let data_bytes = read_string_property(&entry_value, "data").unwrap_or_default();
            easy_payload.set_post_fields(post_value.clone());
            // SAFETY: the MIME structure is alive; libcurl copies the data.
            unsafe {
                let part_pointer = curl_sys::curl_mime_addpart(mime_pointer);
                if part_pointer.is_null() {
                    free_mime(mime_pointer);
                    return Ok(false);
                }
                let name_text = make_c_string(&key_bytes);
                let shown_name = make_c_string(posted_name.get_byte_slice());
                let type_text = make_c_string(mime_type.get_byte_slice());
                let mut form_error = curl_sys::curl_mime_name(part_pointer, name_text.as_ptr());
                if form_error == curl_sys::CURLE_OK {
                    let data_slice = data_bytes.get_byte_slice();
                    form_error = curl_sys::curl_mime_data(
                        part_pointer,
                        data_slice.as_ptr().cast::<c_char>(),
                        data_slice.len(),
                    );
                }
                if form_error == curl_sys::CURLE_OK {
                    form_error = curl_sys::curl_mime_filename(part_pointer, shown_name.as_ptr());
                }
                if form_error == curl_sys::CURLE_OK {
                    form_error = curl_sys::curl_mime_type(part_pointer, type_text.as_ptr());
                }
                if form_error != curl_sys::CURLE_OK {
                    curl_error = form_error;
                }
            }
            continue;
        }
        let field_result = if let PhpValue::Array(inner_array) = &entry_value {
            let mut last_result = Ok(curl_sys::CURLE_OK);
            for (_, inner_value) in inner_array.iterate_entry_items() {
                last_result =
                    add_simple_field(native_context, mime_pointer, &key_bytes, inner_value);
                if last_result.is_err() {
                    break;
                }
            }
            // php-src ignores what adding each element of a nested array
            // returns.
            last_result.map(|_| curl_sys::CURLE_OK)
        } else {
            add_simple_field(native_context, mime_pointer, &key_bytes, &entry_value)
        };
        match field_result {
            Ok(field_error) if field_error != curl_sys::CURLE_OK => curl_error = field_error,
            Ok(_) => {}
            Err(native_error) => {
                free_mime(mime_pointer);
                return Err(native_error);
            }
        }
    }
    easy_payload.set_error_number(curl_error);
    if curl_error != curl_sys::CURLE_OK {
        free_mime(mime_pointer);
        return Ok(false);
    }
    easy_payload.keep_mime_post(mime_pointer);
    // SAFETY: the easy handle is alive and the MIME structure is kept until
    // every handle that may use it is freed.
    let setopt_error =
        unsafe { curl_sys::curl_easy_setopt(curl_easy, curl_sys::CURLOPT_MIMEPOST, mime_pointer) };
    easy_payload.set_error_number(setopt_error);
    Ok(setopt_error == curl_sys::CURLE_OK)
}

/// php-src's `read_cb`: reads the file, opening it the first time.
unsafe extern "C" fn read_file_part(
    buffer_pointer: *mut c_char,
    item_size: usize,
    item_count: usize,
    source_pointer: *mut c_void,
) -> usize {
    // SAFETY: libcurl passes the source it was given and a buffer of
    // `item_size * item_count` bytes.
    let part_source = unsafe { &mut *(source_pointer as *mut FilePartSource) };
    let wanted_length = item_size.saturating_mul(item_count);
    let read_result = run_in_context(|native_context| {
        if part_source.stream_resource.is_none() {
            part_source.stream_resource = php_stream::open_stream(
                native_context,
                &part_source.file_name,
                b"rb",
                StreamOpenFlag::default(),
                None,
            )
            .ok()
            .flatten();
        }
        let stream_resource = part_source.stream_resource.clone()?;
        let php_stream = PhpStream::find_resource_stream(&stream_resource)?;
        match php_stream.read_bytes(native_context, wanted_length) {
            Some(read_bytes) => Some(read_bytes),
            None => {
                php_stream::close_stream_resource(native_context, &stream_resource);
                part_source.stream_resource = None;
                None
            }
        }
    })
    .flatten();
    let Some(read_bytes) = read_result else {
        return curl_sys::CURL_READFUNC_ABORT;
    };
    let copied_length = read_bytes.len().min(wanted_length);
    // SAFETY: the buffer holds `wanted_length` bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(
            read_bytes.as_ptr(),
            buffer_pointer.cast::<u8>(),
            copied_length,
        )
    };
    copied_length
}

/// php-src's `seek_cb`.
unsafe extern "C" fn seek_file_part(
    source_pointer: *mut c_void,
    seek_offset: curl_sys::curl_off_t,
    seek_origin: c_int,
) -> c_int {
    // SAFETY: libcurl passes the source it was given.
    let part_source = unsafe { &*(source_pointer as *const FilePartSource) };
    let Some(stream_resource) = &part_source.stream_resource else {
        return curl_sys::CURL_SEEKFUNC_CANTSEEK;
    };
    let Some(php_stream) = PhpStream::find_resource_stream(stream_resource) else {
        return curl_sys::CURL_SEEKFUNC_CANTSEEK;
    };
    let has_moved = run_in_context(|native_context| {
        php_stream.seek_position(native_context, seek_offset, i64::from(seek_origin))
    })
    .unwrap_or(false);
    if has_moved {
        curl_sys::CURL_SEEKFUNC_OK
    } else {
        curl_sys::CURL_SEEKFUNC_CANTSEEK
    }
}

/// php-src's `free_cb`: closes the file.
unsafe extern "C" fn free_file_part(source_pointer: *mut c_void) {
    // SAFETY: libcurl passes the source it was given, which outlives the
    // MIME structure.
    let part_source = unsafe { &mut *(source_pointer as *mut FilePartSource) };
    if let Some(stream_resource) = part_source.stream_resource.take() {
        run_in_context(|native_context| {
            php_stream::close_stream_resource(native_context, &stream_resource)
        });
    }
}
