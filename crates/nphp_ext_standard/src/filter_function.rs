//! The stream filter functions (php-src's `streamsfuncs.c` and
//! `user_filters.c`): `stream_filter_append()` and the others, the bucket
//! functions a user filter calls, and `php_user_filter`'s own methods.
//! The filters themselves are in [`nphp_ext_api::php_stream`].

use std::rc::Rc;

use nphp_ext_api::php_stream::{
    self, BRIGADE_RESOURCE_TYPE, BUCKET_RESOURCE_TYPE, BucketBrigade, FILTER_CHAIN_ALL,
    FILTER_CHAIN_READ, FILTER_CHAIN_WRITE, FILTER_RESOURCE_TYPE, FilterBucket, StreamFilter,
};
use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString, PhpValue,
    ResourceHandle,
};

/// `php_user_filter::filter()`'s answer when a subclass doesn't override
/// it (`PSFS_ERR_FATAL`).
const DEFAULT_FILTER_STATUS: i64 = 0;

/// `stream_filter_append($stream, string $filter_name, int $mode = 0, mixed $params = null)`
pub fn run_stream_filter_append(native_context: &mut dyn NativeContext) -> NativeResult {
    apply_stream_filter(native_context, true)
}

/// `stream_filter_prepend($stream, string $filter_name, int $mode = 0, mixed $params = null)`
pub fn run_stream_filter_prepend(native_context: &mut dyn NativeContext) -> NativeResult {
    apply_stream_filter(native_context, false)
}

/// `stream_filter_remove($stream_filter): bool`
pub fn run_stream_filter_remove(native_context: &mut dyn NativeContext) -> NativeResult {
    let argument_value = native_context.read_argument(0).resolve_reference();
    let PhpValue::Resource(filter_resource) = argument_value else {
        return Err(php_stream::create_resource_type_error(
            native_context,
            0,
            "stream_filter",
            &argument_value,
        ));
    };
    let Some(stream_filter) = filter_resource.get_payload::<StreamFilter>() else {
        return Err(create_invalid_resource_error(
            native_context,
            "resource",
            FILTER_RESOURCE_TYPE,
        ));
    };
    let removed_result = match stream_filter.find_owner_stream() {
        Some(php_stream) if !php_stream.is_stream_busy() => {
            php_stream.remove_stream_filter(native_context, &stream_filter)
        }
        _ => false,
    };
    if !removed_result {
        native_context.report_warning("Unable to flush filter, not removing");
    }
    Ok(PhpValue::Bool(removed_result))
}

/// `stream_filter_register(string $filter_name, string $class): bool`
pub fn run_stream_filter_register(native_context: &mut dyn NativeContext) -> NativeResult {
    let filter_name = native_context.read_string_argument(0);
    let class_name = native_context.read_string_argument(1);
    if filter_name.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "filter_name",
            "must be a non-empty string",
        ));
    }
    if class_name.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "class",
            "must be a non-empty string",
        ));
    }
    let filter_registry = php_stream::read_filter_registry(native_context);
    Ok(PhpValue::Bool(filter_registry.register_user_filter(
        filter_name.get_byte_slice(),
        class_name,
    )))
}

/// `stream_get_filters(): array`
pub fn run_stream_get_filters(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut name_array = PhpArray::create_empty();
    for filter_name in php_stream::read_filter_registry(native_context).collect_filter_names() {
        let _ = name_array.push_value(PhpValue::String(PhpString::from(filter_name)));
    }
    Ok(PhpValue::Array(name_array))
}

/// `stream_bucket_make_writeable($brigade): ?StreamBucket`
pub fn run_stream_bucket_make_writeable(native_context: &mut dyn NativeContext) -> NativeResult {
    let bucket_brigade = read_brigade_argument(native_context)?;
    match bucket_brigade.take_head_bucket() {
        Some(filter_bucket) => create_bucket_object(native_context, filter_bucket),
        None => Ok(PhpValue::Null),
    }
}

/// `stream_bucket_append($brigade, StreamBucket $bucket): void`
pub fn run_stream_bucket_append(native_context: &mut dyn NativeContext) -> NativeResult {
    attach_bucket_object(native_context, true)
}

/// `stream_bucket_prepend($brigade, StreamBucket $bucket): void`
pub fn run_stream_bucket_prepend(native_context: &mut dyn NativeContext) -> NativeResult {
    attach_bucket_object(native_context, false)
}

/// `stream_bucket_new($stream, string $buffer): StreamBucket`
pub fn run_stream_bucket_new(native_context: &mut dyn NativeContext) -> NativeResult {
    php_stream::read_stream_argument(native_context, 0, "stream")?;
    let buffer_text = native_context.read_string_argument(1);
    let filter_bucket = FilterBucket::create_bucket(buffer_text.get_byte_slice().to_vec());
    create_bucket_object(native_context, filter_bucket)
}

/// `php_user_filter::filter($in, $out, &$consumed, bool $closing): int`
pub fn run_user_filter_filter(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(DEFAULT_FILTER_STATUS))
}

/// `php_user_filter::onCreate(): bool`
pub fn run_user_filter_on_create(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(true))
}

/// `php_user_filter::onClose(): void`
pub fn run_user_filter_on_close(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Null)
}

/// php-src's `apply_filter_to_stream()`: the filter on the chains `$mode`
/// says (or, with 0, the chains the stream's mode uses). Its resource is
/// the last filter made; false when one couldn't be made or attached.
fn apply_stream_filter(native_context: &mut dyn NativeContext, is_appended: bool) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let filter_name = native_context.read_string_argument(1);
    let mut chain_mode = native_context.read_optional_int_argument(2).unwrap_or(0);
    let filter_params = native_context
        .is_argument_passed(3)
        .then(|| native_context.read_argument(3).resolve_reference());
    if chain_mode & FILTER_CHAIN_ALL == 0 {
        let mode_text = php_stream.get_mode_text();
        if mode_text.contains(&b'r') || mode_text.contains(&b'+') {
            chain_mode |= FILTER_CHAIN_READ;
        }
        if mode_text.contains(&b'w') || mode_text.contains(&b'+') || mode_text.contains(&b'a') {
            chain_mode |= FILTER_CHAIN_WRITE;
        }
    }
    let mut last_filter = None;
    for (chain_flag, is_read_chain) in [(FILTER_CHAIN_READ, true), (FILTER_CHAIN_WRITE, false)] {
        if chain_mode & chain_flag == 0 {
            continue;
        }
        let Some(stream_filter) = php_stream::create_stream_filter(
            native_context,
            filter_name.get_byte_slice(),
            filter_params.as_ref(),
        ) else {
            return Ok(PhpValue::Bool(false));
        };
        if !php_stream.attach_stream_filter(
            native_context,
            &stream_filter,
            is_read_chain,
            is_appended,
        ) {
            return Ok(PhpValue::Bool(false));
        }
        last_filter = Some(stream_filter);
    }
    let Some(stream_filter) = last_filter else {
        return Ok(PhpValue::Bool(false));
    };
    let filter_resource =
        ResourceHandle::create_resource(FILTER_RESOURCE_TYPE, stream_filter.clone());
    stream_filter.set_filter_resource(filter_resource.clone());
    Ok(PhpValue::Resource(filter_resource))
}

/// php-src's `php_stream_bucket_attach()`: the bucket of the object (with
/// the object's `$data`) goes to the brigade, off the one it was on.
fn attach_bucket_object(native_context: &mut dyn NativeContext, is_appended: bool) -> NativeResult {
    let bucket_brigade = read_brigade_argument(native_context)?;
    let PhpValue::Object(bucket_object) = native_context.read_argument(1).resolve_reference()
    else {
        return Ok(PhpValue::Null);
    };
    let bucket_value = native_context
        .get_engine_inspector()
        .read_scoped_property(&bucket_object, b"StreamBucket", b"bucket", false)?
        .resolve_reference();
    let filter_bucket = match &bucket_value {
        PhpValue::Resource(bucket_resource) => bucket_resource
            .get_payload::<FilterBucket>()
            .ok_or_else(|| {
                create_invalid_resource_error(native_context, "resource", BUCKET_RESOURCE_TYPE)
            })?,
        _ => {
            return Err(create_invalid_resource_error(
                native_context,
                "argument",
                BUCKET_RESOURCE_TYPE,
            ));
        }
    };
    let data_value = native_context
        .get_engine_inspector()
        .read_scoped_property(&bucket_object, b"StreamBucket", b"data", false)?
        .resolve_reference();
    if let PhpValue::String(data_text) = data_value {
        *filter_bucket.bucket_bytes.borrow_mut() = data_text.get_byte_slice().to_vec();
    }
    if is_appended {
        bucket_brigade.append_bucket(filter_bucket);
    } else {
        bucket_brigade.prepend_bucket(filter_bucket);
    }
    Ok(PhpValue::Null)
}

/// A `StreamBucket` object for the bucket: `$bucket` (a "userfilter.bucket"
/// resource), `$data`, `$datalen` and `$dataLength`.
fn create_bucket_object(
    native_context: &mut dyn NativeContext,
    filter_bucket: Rc<FilterBucket>,
) -> NativeResult {
    let bucket_bytes = filter_bucket.bucket_bytes.borrow().clone();
    let bucket_resource = ResourceHandle::create_resource(BUCKET_RESOURCE_TYPE, filter_bucket);
    let bucket_object = native_context.create_bare_object("StreamBucket")?;
    let byte_count = bucket_bytes.len() as i64;
    let engine_inspector = native_context.get_engine_inspector();
    for (property_name, property_value) in [
        (b"bucket".as_slice(), PhpValue::Resource(bucket_resource)),
        (
            b"data".as_slice(),
            PhpValue::String(PhpString::from(bucket_bytes)),
        ),
        (b"datalen".as_slice(), PhpValue::Int(byte_count)),
        (b"dataLength".as_slice(), PhpValue::Int(byte_count)),
    ] {
        engine_inspector.write_scoped_property(
            &bucket_object,
            b"StreamBucket",
            property_name,
            property_value,
            false,
        )?;
    }
    Ok(PhpValue::Object(bucket_object))
}

/// The brigade argument (`$brigade`): a `TypeError` when it isn't one.
fn read_brigade_argument(
    native_context: &mut dyn NativeContext,
) -> Result<Rc<BucketBrigade>, NativeError> {
    let argument_value = native_context.read_argument(0).resolve_reference();
    let PhpValue::Resource(brigade_resource) = argument_value else {
        return Err(php_stream::create_resource_type_error(
            native_context,
            0,
            "brigade",
            &argument_value,
        ));
    };
    brigade_resource
        .get_payload::<BucketBrigade>()
        .ok_or_else(|| {
            create_invalid_resource_error(native_context, "resource", BRIGADE_RESOURCE_TYPE)
        })
}

/// php-src's `zend_fetch_resource()` error: "f(): supplied resource is not
/// a valid stream filter resource".
fn create_invalid_resource_error(
    native_context: &mut dyn NativeContext,
    supplied_kind: &str,
    resource_type: &str,
) -> NativeError {
    NativeError::create_type_error(format!(
        "{}(): supplied {supplied_kind} is not a valid {resource_type} resource",
        native_context.get_function_name()
    ))
}
