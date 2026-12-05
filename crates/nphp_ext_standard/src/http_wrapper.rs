//! The `http://` and `https://` stream wrappers, ported from php-src's
//! `ext/standard/http_fopen_wrapper.c`: a request over a socket of the
//! `tcp` (or openssl's `ssl`) transport, with the `http` context options
//! (`method`, `header`, `content`, `user_agent`, `proxy`,
//! `request_fulluri`, `follow_location`, `max_redirects`,
//! `protocol_version`, `timeout`, `ignore_errors`, `auto_decode`), the
//! response headers as `$http_response_header`, the stream's
//! `wrapper_data` and `http_get_last_response_headers()`, chunked bodies
//! through the `dechunk` filter, redirects, and PHP's warnings ("Failed to
//! open stream: HTTP request failed! HTTP/1.1 404 Not Found").
//!
//! The stream the wrapper gives is the socket itself, positioned at the
//! start of the body, as in php-src.

use std::rc::Rc;
use std::time::Duration;

use nphp_ext_api::php_stream::socket_transport;
use nphp_ext_api::php_stream::{
    self, NativeWrapperEntry, PhpStream, StreamContext, StreamOpenFlag,
};
use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString, PhpValue,
    ResourceHandle,
};

use crate::url_function::{UrlPartSet, decode_url_bytes, encode_base64_bytes, parse_url_bytes};

/// `PHP_URL_REDIRECT_MAX`.
const REDIRECT_LIMIT: i64 = 20;
/// `HTTP_HEADER_MAX_LOCATION_SIZE`.
const LOCATION_SIZE_LIMIT: usize = 8182;
/// The longest status line php-src reads in one go (`tmp_line[128]`).
const STATUS_LINE_LIMIT: usize = 127;

/// `HTTP_HEADER_*`: the headers the user gave.
const USER_AGENT_HEADER: u32 = 1;
const HOST_HEADER: u32 = 2;
const AUTH_HEADER: u32 = 4;
const FROM_HEADER: u32 = 8;
const CONTENT_LENGTH_HEADER: u32 = 16;
const CONTENT_TYPE_HEADER: u32 = 32;
const CONNECTION_HEADER: u32 = 64;

/// `HTTP_WRAPPER_*`: how a request was made.
const HEADER_INIT_FLAG: u32 = 1;
const REDIRECTED_FLAG: u32 = 2;
const KEEP_METHOD_FLAG: u32 = 4;
const STRIP_AUTH_FLAG: u32 = 8;
/// php-src's `STREAM_ONLY_GET_HEADERS` (`get_headers()`): an error status
/// still opens the stream.
const ONLY_HEADERS_FLAG: u32 = 16;

/// The `http://` wrapper (php-src's `php_stream_http_wrapper`), which the
/// standard extension registers.
pub const HTTP_WRAPPER_ENTRY: NativeWrapperEntry = NativeWrapperEntry {
    protocol_name: "http",
    wrapper_label: "http",
    open_stream: php_stream::open_no_backend,
    path_operations: None,
    is_url: true,
    make_stream: Some(open_http_url),
};

/// The same wrapper as `https://`, which the openssl extension registers.
pub const HTTPS_WRAPPER_ENTRY: NativeWrapperEntry = NativeWrapperEntry {
    protocol_name: "https",
    wrapper_label: "http",
    open_stream: php_stream::open_no_backend,
    path_operations: None,
    is_url: true,
    make_stream: Some(open_http_url),
};

/// php-src's `php_stream_http_response_header_info`.
struct ResponseHeaderInfo {
    has_chunked_body: bool,
    file_size: u64,
    has_error: bool,
    follows_location: bool,
    location_bytes: Option<Vec<u8>>,
}

/// What one request (of a chain of redirects) works with.
struct HttpRequest<'request> {
    path_bytes: &'request [u8],
    mode_bytes: &'request [u8],
    stream_context: Option<&'request ResourceHandle>,
    request_flags: u32,
    /// The wrapper whose options name the proxy and the timeout (php-src's
    /// `wrapper->wops->label`): `http`, or `ftp` for an FTP URL read
    /// through an HTTP proxy.
    option_label: &'static str,
}

/// php-src's `php_stream_url_wrap_http()`: the request and its
/// redirects; then `$http_response_header` and the last response's
/// headers for `http_get_last_response_headers()`.
fn open_http_url(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    mode_bytes: &[u8],
    open_flag: StreamOpenFlag,
    stream_context: Option<ResourceHandle>,
) -> Result<Option<ResourceHandle>, NativeError> {
    let stream_context =
        stream_context.unwrap_or_else(|| php_stream::ensure_default_context(native_context));
    let header_flag = if open_flag.is_header_only {
        ONLY_HEADERS_FLAG
    } else {
        0
    };
    run_wrapper_request(
        native_context,
        path_bytes,
        mode_bytes,
        &stream_context,
        "http",
        HEADER_INIT_FLAG | header_flag,
    )
}

/// `get_headers(string $url, bool $associative = false, $context =
/// null): array|false`: the response headers of a request (of every
/// response, with redirects), as a list or keyed by name.
pub fn run_get_headers(native_context: &mut dyn NativeContext) -> NativeResult {
    crate::file_function::check_path_has_nul(native_context, 0, "url")?;
    let url_text = native_context.read_string_argument(0);
    let is_associative =
        native_context.get_argument_count() > 1 && native_context.read_bool_argument(1);
    let stream_context = if native_context.get_argument_count() > 2 {
        php_stream::read_context_argument(native_context, 2, false)?
    } else {
        None
    };
    // php-src's `STREAM_USE_URL`.
    if !php_stream::is_url_path(native_context, url_text.get_byte_slice()) {
        native_context.report_warning("This function may only be used against URLs");
        return Ok(PhpValue::Bool(false));
    }
    let opened_handle = php_stream::open_stream(
        native_context,
        url_text.get_byte_slice(),
        b"r",
        StreamOpenFlag {
            report_errors: true,
            is_header_only: true,
            ..StreamOpenFlag::default()
        },
        stream_context,
    )?;
    let Some(opened_handle) = opened_handle else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(opened_stream) = PhpStream::find_resource_stream(&opened_handle) else {
        return Ok(PhpValue::Bool(false));
    };
    let wrapper_data = opened_stream.describe_meta_data().wrapper_data;
    opened_stream.close_stream(native_context);
    let Some(PhpValue::Array(header_array)) = wrapper_data else {
        return Ok(PhpValue::Bool(false));
    };
    let mut result_array = PhpArray::create_empty();
    for (_, header_value) in header_array.iterate_entry_items() {
        let PhpValue::String(header_line) = header_value.resolve_reference() else {
            continue;
        };
        let line_bytes = header_line.get_byte_slice();
        let colon_index = line_bytes
            .iter()
            .take_while(|line_byte| **line_byte != 0)
            .position(|line_byte| *line_byte == b':');
        let (true, Some(colon_index)) = (is_associative, colon_index) else {
            let _ = result_array.push_value(PhpValue::String(header_line.clone()));
            continue;
        };
        let mut value_start = colon_index + 1;
        while value_start < line_bytes.len() && is_c_space(line_bytes[value_start]) {
            value_start += 1;
        }
        let header_key =
            nphp_ext_api::ArrayKey::String(PhpString::from(&line_bytes[..colon_index]));
        let header_text = PhpValue::String(PhpString::from(&line_bytes[value_start..]));
        match result_array.get_value_mut(&header_key) {
            None => result_array.set_value(header_key, header_text),
            Some(previous_value) => {
                // A header seen again becomes a list of its values.
                if !matches!(previous_value, PhpValue::Array(_)) {
                    let first_value = std::mem::replace(previous_value, PhpValue::Null);
                    *previous_value = PhpValue::Array(PhpArray::create_list(vec![first_value]));
                }
                if let PhpValue::Array(value_array) = previous_value {
                    let _ = value_array.push_value(header_text);
                }
            }
        }
    }
    Ok(PhpValue::Array(result_array))
}

/// C's `isspace()`.
fn is_c_space(text_byte: u8) -> bool {
    matches!(text_byte, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

/// php-src's `php_stream_url_wrap_http()` for a wrapper: `http`, or the
/// `ftp` wrapper's read through its `proxy` option.
pub(crate) fn open_http_wrapper_url(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    mode_bytes: &[u8],
    stream_context: Option<ResourceHandle>,
    option_label: &'static str,
) -> Result<Option<ResourceHandle>, NativeError> {
    let stream_context =
        stream_context.unwrap_or_else(|| php_stream::ensure_default_context(native_context));
    run_wrapper_request(
        native_context,
        path_bytes,
        mode_bytes,
        &stream_context,
        option_label,
        HEADER_INIT_FLAG,
    )
}

/// The request chain of [`open_http_wrapper_url`] with `request_flags`;
/// then `$http_response_header` and the headers of
/// `http_get_last_response_headers()`.
fn run_wrapper_request(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    mode_bytes: &[u8],
    stream_context: &ResourceHandle,
    option_label: &'static str,
    request_flags: u32,
) -> Result<Option<ResourceHandle>, NativeError> {
    let mut response_headers = None;
    let opened_stream = run_http_request(
        native_context,
        HttpRequest {
            path_bytes,
            mode_bytes,
            stream_context: Some(stream_context),
            request_flags,
            option_label,
        },
        REDIRECT_LIMIT,
        &mut response_headers,
    )?;
    native_context
        .get_extension_state()
        .get_state::<php_stream::StreamRegistry>()
        .last_http_headers = response_headers.clone();
    if let Some(response_headers) = response_headers {
        native_context
            .write_caller_variable(b"http_response_header", PhpValue::Array(response_headers));
    }
    Ok(opened_stream)
}

/// `http_get_last_response_headers(): ?array`.
pub fn run_http_get_last_response_headers(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(native_context
        .get_extension_state()
        .get_state::<php_stream::StreamRegistry>()
        .last_http_headers
        .clone()
        .map_or(PhpValue::Null, PhpValue::Array))
}

/// `http_clear_last_response_headers(): void`.
pub fn run_http_clear_last_response_headers(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    native_context
        .get_extension_state()
        .get_state::<php_stream::StreamRegistry>()
        .last_http_headers = None;
    Ok(PhpValue::Null)
}

/// An `http` context option.
fn find_http_option(
    stream_context: Option<&ResourceHandle>,
    option_name: &str,
) -> Option<PhpValue> {
    php_stream::find_context_option(stream_context, b"http", option_name.as_bytes())
}

/// The bytes of a string option, `None` for any other type.
fn find_string_bytes(option_value: Option<PhpValue>) -> Option<Vec<u8>> {
    match option_value {
        Some(PhpValue::String(option_text)) => Some(option_text.get_byte_slice().to_vec()),
        _ => None,
    }
}

/// php-src's `php_trim()` of both ends with its default characters.
fn trim_whitespace(text_bytes: &[u8]) -> &[u8] {
    let is_trimmed = |text_byte: &u8| matches!(text_byte, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0B);
    let start_index = text_bytes
        .iter()
        .position(|text_byte| !is_trimmed(text_byte))
        .unwrap_or(text_bytes.len());
    let end_index = text_bytes
        .iter()
        .rposition(|text_byte| !is_trimmed(text_byte))
        .map_or(start_index, |last_index| last_index + 1);
    &text_bytes[start_index..end_index.max(start_index)]
}

/// php-src's `next_header_line()`: the index after the line's end.
fn find_next_line(header_bytes: &[u8], mut line_index: usize) -> usize {
    while line_index < header_bytes.len()
        && header_bytes[line_index] != b'\r'
        && header_bytes[line_index] != b'\n'
    {
        line_index += 1;
    }
    if header_bytes.get(line_index) == Some(&b'\r') {
        line_index += 1;
    }
    if header_bytes.get(line_index) == Some(&b'\n') {
        line_index += 1;
    }
    line_index
}

/// php-src's `strip_header()`: removes every line of a header (and its
/// folded lines) from both the headers and their lowercase copy.
fn strip_header(header_bytes: &mut Vec<u8>, lower_bytes: &mut Vec<u8>, header_name: &[u8]) {
    let mut line_index = 0;
    while line_index < lower_bytes.len() {
        if !lower_bytes[line_index..].starts_with(header_name) {
            line_index = find_next_line(lower_bytes, line_index);
            continue;
        }
        let mut colon_index = line_index + header_name.len();
        while matches!(lower_bytes.get(colon_index), Some(b' ' | b'\t')) {
            colon_index += 1;
        }
        if lower_bytes.get(colon_index) != Some(&b':') {
            line_index = find_next_line(lower_bytes, line_index);
            continue;
        }
        let mut next_index = find_next_line(lower_bytes, line_index);
        while matches!(lower_bytes.get(next_index), Some(b' ' | b'\t')) {
            next_index = find_next_line(lower_bytes, next_index);
        }
        let mut cut_start = line_index;
        if next_index >= lower_bytes.len() {
            while cut_start > 0 && matches!(lower_bytes[cut_start - 1], b'\r' | b'\n') {
                cut_start -= 1;
            }
        }
        header_bytes.drain(cut_start..next_index);
        lower_bytes.drain(cut_start..next_index);
        line_index = cut_start;
    }
}

/// php-src's `check_has_header()`: a header at the start of a line.
fn has_header(lower_bytes: &[u8], header_name: &[u8]) -> bool {
    let mut search_index = 0;
    while let Some(found_offset) = lower_bytes[search_index..]
        .windows(header_name.len())
        .position(|window_bytes| window_bytes == header_name)
    {
        let found_index = search_index + found_offset;
        if found_index == 0
            || (found_index >= 2
                && lower_bytes[found_index - 1] == b'\n'
                && lower_bytes[found_index - 2] == b'\r')
        {
            return true;
        }
        search_index = found_index + 1;
    }
    false
}

/// php-src's `php_stream_handle_proxy_authorization_header()`: the
/// `Proxy-Authorization` line of the user's headers, for a `CONNECT`.
fn find_proxy_authorization(header_bytes: &[u8]) -> Option<Vec<u8>> {
    const HEADER_NAME: &[u8] = b"Proxy-Authorization:";
    let mut line_index = 0;
    loop {
        while matches!(header_bytes.get(line_index), Some(b' ' | b'\t')) {
            line_index += 1;
        }
        let mut end_index = line_index;
        while end_index < header_bytes.len()
            && !matches!(header_bytes[end_index], 0 | b':' | b'\r' | b'\n')
        {
            end_index += 1;
        }
        if header_bytes.get(end_index) == Some(&b':') {
            end_index += 1;
            let is_proxy_header =
                header_bytes[line_index..end_index].eq_ignore_ascii_case(HEADER_NAME);
            while end_index < header_bytes.len()
                && !matches!(header_bytes[end_index], 0 | b'\r' | b'\n')
            {
                end_index += 1;
            }
            if is_proxy_header {
                let mut header_line = header_bytes[line_index..end_index].to_vec();
                header_line.extend_from_slice(b"\r\n");
                return Some(header_line);
            }
        }
        line_index = end_index;
        while matches!(header_bytes.get(line_index), Some(b'\r' | b'\n')) {
            line_index += 1;
        }
        if line_index >= header_bytes.len() || header_bytes[line_index] == 0 {
            return None;
        }
    }
}

/// C's `atoi()`.
fn parse_leading_number(text_bytes: &[u8]) -> i64 {
    let mut text_index = 0;
    while matches!(
        text_bytes.get(text_index),
        Some(b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
    ) {
        text_index += 1;
    }
    let is_negative = text_bytes.get(text_index) == Some(&b'-');
    if matches!(text_bytes.get(text_index), Some(b'-' | b'+')) {
        text_index += 1;
    }
    let mut parsed_number: i64 = 0;
    while let Some(digit_byte) = text_bytes
        .get(text_index)
        .filter(|text_byte| text_byte.is_ascii_digit())
    {
        parsed_number = parsed_number
            .wrapping_mul(10)
            .wrapping_add(i64::from(digit_byte - b'0'));
        text_index += 1;
    }
    if is_negative {
        -parsed_number
    } else {
        parsed_number
    }
}

/// php-src's `php_stream_http_response_header_trim()`: drops the line
/// end and trailing blanks; whether there were blanks.
fn trim_header_line(header_line: &mut Vec<u8>) -> bool {
    while matches!(header_line.last(), Some(b'\n' | b'\r')) {
        header_line.pop();
    }
    let has_blank = matches!(header_line.last(), Some(b' ' | b'\t'));
    while matches!(header_line.last(), Some(b' ' | b'\t')) {
        header_line.pop();
    }
    has_blank
}

/// Whether a header line starts with a name, case-insensitively.
fn starts_with_name(header_bytes: &[u8], header_name: &[u8]) -> bool {
    header_bytes.len() >= header_name.len()
        && header_bytes[..header_name.len()].eq_ignore_ascii_case(header_name)
}

/// php-src's `php_stream_http_response_headers_parse()`: folds a
/// continuation line into the last header (true), or parses the last
/// header and keeps it (false).
#[allow(clippy::too_many_arguments)]
fn parse_response_header(
    native_context: &mut dyn NativeContext,
    stream_context: Option<&ResourceHandle>,
    last_header: &mut Option<Vec<u8>>,
    header_line: Option<&mut Vec<u8>>,
    response_code: i64,
    response_headers: &mut PhpArray,
    header_info: &mut ResponseHeaderInfo,
) -> bool {
    if let Some(header_line) = header_line
        && !matches!(header_line.first(), Some(b'\n' | b'\r'))
    {
        if trim_header_line(header_line) && header_line.is_empty() {
            return true;
        }
        if matches!(header_line.first(), Some(b' ' | b'\t')) {
            let folded_start = header_line
                .iter()
                .position(|line_byte| !matches!(line_byte, b' ' | b'\t'))
                .unwrap_or(header_line.len());
            let last_bytes = last_header.get_or_insert_with(Vec::new);
            last_bytes.push(b' ');
            last_bytes.extend_from_slice(&header_line[folded_start..]);
            return true;
        }
    }
    let header_text = last_header.take().unwrap_or_default();
    let Some(colon_index) = header_text
        .iter()
        .position(|header_byte| *header_byte == b':')
    else {
        header_info.has_error = true;
        php_stream::log_wrapper_error(
            native_context,
            "HTTP invalid response format (no colon in header line)!".to_string(),
        );
        return false;
    };
    if header_text[1.min(colon_index)..colon_index]
        .iter()
        .any(|name_byte| matches!(name_byte, b' ' | b'\t'))
    {
        header_info.has_error = true;
        php_stream::log_wrapper_error(
            native_context,
            "HTTP invalid response format (space in header name)!".to_string(),
        );
        return false;
    }
    let mut value_index = colon_index + 1;
    while value_index + 1 < header_text.len() && matches!(header_text[value_index], b' ' | b'\t') {
        value_index += 1;
    }
    // php-src reads the value as a C string.
    let value_bytes = {
        let raw_value = &header_text[value_index.min(header_text.len())..];
        &raw_value[..raw_value
            .iter()
            .position(|value_byte| *value_byte == 0)
            .unwrap_or(raw_value.len())]
    };
    let mut should_store = true;
    if starts_with_name(&header_text, b"Location:") {
        if let Some(follow_value) = find_http_option(stream_context, "follow_location") {
            header_info.follows_location = native_context.convert_to_bool(&follow_value);
        } else if !((300..304).contains(&response_code)
            || response_code == 307
            || response_code == 308)
        {
            header_info.follows_location = false;
        }
        if value_bytes.len() > LOCATION_SIZE_LIMIT {
            header_info.has_error = true;
            php_stream::log_wrapper_error(
                native_context,
                format!(
                    "HTTP Location header size is over the limit of {LOCATION_SIZE_LIMIT} bytes"
                ),
            );
            return false;
        }
        header_info.location_bytes = Some(value_bytes.to_vec());
    } else if starts_with_name(&header_text, b"Content-Type:") {
        php_stream::notify_stream_context(
            native_context,
            stream_context,
            php_stream::NOTIFY_MIME_TYPE_IS,
            php_stream::NOTIFY_SEVERITY_INFO,
            Some(value_bytes),
            0,
            0,
            0,
        );
    } else if starts_with_name(&header_text, b"Content-Length:") {
        if value_bytes.first().is_some_and(u8::is_ascii_digit)
            && value_bytes.iter().all(u8::is_ascii_digit)
        {
            let parsed_size = std::str::from_utf8(value_bytes)
                .ok()
                .and_then(|size_text| size_text.parse::<u64>().ok())
                .unwrap_or(u64::MAX);
            header_info.file_size = parsed_size.min(i64::MAX as u64);
            php_stream::notify_stream_context(
                native_context,
                stream_context,
                php_stream::NOTIFY_FILE_SIZE_IS,
                php_stream::NOTIFY_SEVERITY_INFO,
                Some(&header_text),
                0,
                0,
                header_info.file_size as i64,
            );
        }
    } else if starts_with_name(&header_text, b"Transfer-Encoding:")
        && starts_with_name(value_bytes, b"Chunked")
    {
        let is_decoded = find_http_option(stream_context, "auto_decode")
            .is_none_or(|decode_value| native_context.convert_to_bool(&decode_value));
        if is_decoded {
            header_info.has_chunked_body = true;
            should_store = false;
        }
    }
    if should_store {
        let _ = response_headers.push_value(PhpValue::String(PhpString::from(header_text)));
    }
    false
}

/// Whether any byte of a URL part is a control character once decoded
/// (php-src's `php_stream_http_url_component_has_cntrl()`).
fn has_control_byte(url_part: Option<&Vec<u8>>) -> bool {
    url_part.is_some_and(|part_bytes| {
        decode_url_bytes(part_bytes, false)
            .iter()
            .any(u8::is_ascii_control)
    })
}

/// The `timeout` option as a duration, or why it can't be one.
fn read_request_timeout(
    native_context: &mut dyn NativeContext,
    stream_context: Option<&ResourceHandle>,
    option_label: &str,
) -> Result<Option<Duration>, String> {
    let Some(timeout_value) =
        php_stream::find_context_option(stream_context, option_label.as_bytes(), b"timeout")
    else {
        return Ok(php_stream::make_socket_duration(
            socket_transport::read_default_timeout_seconds(native_context),
            0,
        ));
    };
    let timeout_seconds = native_context.convert_to_float(&timeout_value);
    let timeout_limit = u64::MAX as f64 / 1_000_000.0;
    if timeout_seconds > timeout_limit {
        return Err(format!(
            "timeout must be lower than {}",
            timeout_limit as u64
        ));
    }
    Ok(socket_transport::make_timeout_duration(timeout_seconds))
}

/// php-src's `php_stream_url_wrap_http_ex()`: one request; a redirect
/// runs the next one.
fn run_http_request(
    native_context: &mut dyn NativeContext,
    http_request: HttpRequest<'_>,
    mut redirect_limit: i64,
    response_headers: &mut Option<PhpArray>,
) -> Result<Option<ResourceHandle>, NativeError> {
    let HttpRequest {
        path_bytes,
        mode_bytes,
        stream_context,
        request_flags,
        option_label,
    } = http_request;
    let is_header_init = request_flags & HEADER_INIT_FLAG != 0;
    let is_redirected = request_flags & REDIRECTED_FLAG != 0;
    let keeps_method = request_flags & KEEP_METHOD_FLAG != 0;
    let only_headers = request_flags & ONLY_HEADERS_FLAG != 0;
    if redirect_limit < 1 {
        php_stream::log_wrapper_error(
            native_context,
            "Redirection limit reached, aborting".to_string(),
        );
        return Ok(None);
    }
    let Some(mut url_parts) = parse_url_bytes(path_bytes) else {
        return Ok(None);
    };
    let scheme_bytes = url_parts.scheme_part.clone().unwrap_or_default();
    let is_http_scheme =
        scheme_bytes.eq_ignore_ascii_case(b"http") || scheme_bytes.eq_ignore_ascii_case(b"https");
    let proxy_bytes = find_string_bytes(php_stream::find_context_option(
        stream_context,
        option_label.as_bytes(),
        b"proxy",
    ))
    .filter(|proxy_bytes| !proxy_bytes.is_empty());
    let mut uses_ssl = false;
    let mut uses_full_uri = false;
    let uses_proxy = proxy_bytes.is_some();
    let transport_address = if !is_http_scheme {
        // A redirect to another scheme (an `ftp://` URL): its own wrapper
        // opens it, unless an HTTP proxy is set.
        let Some(proxy_bytes) = proxy_bytes else {
            let open_flag = StreamOpenFlag {
                report_errors: true,
                ..StreamOpenFlag::default()
            };
            return php_stream::open_stream(
                native_context,
                path_bytes,
                mode_bytes,
                open_flag,
                stream_context.cloned(),
            );
        };
        uses_full_uri = true;
        proxy_bytes
    } else {
        if mode_bytes
            .iter()
            .any(|mode_byte| matches!(mode_byte, b'a' | b'w' | b'x' | b'+'))
        {
            php_stream::log_wrapper_error(
                native_context,
                "HTTP wrapper does not support writeable connections".to_string(),
            );
            return Ok(None);
        }
        if let Some(fulluri_value) = find_http_option(stream_context, "request_fulluri") {
            uses_full_uri = native_context.convert_to_bool(&fulluri_value);
        }
        uses_ssl = scheme_bytes.eq_ignore_ascii_case(b"https");
        if url_parts.port_part.unwrap_or(0) == 0 {
            url_parts.port_part = Some(if uses_ssl { 443 } else { 80 });
        }
        match proxy_bytes {
            Some(proxy_bytes) => proxy_bytes,
            None => {
                let mut transport_address = if uses_ssl {
                    b"ssl://".to_vec()
                } else {
                    b"tcp://".to_vec()
                };
                transport_address
                    .extend_from_slice(url_parts.host_part.as_deref().unwrap_or_default());
                transport_address
                    .extend_from_slice(format!(":{}", url_parts.port_part.unwrap_or(0)).as_bytes());
                transport_address
            }
        }
    };
    if uses_full_uri
        && path_bytes
            .iter()
            .any(|path_byte| matches!(path_byte, b'\n' | b'\r'))
    {
        php_stream::log_wrapper_error(
            native_context,
            "HTTP wrapper full URI path does not allow CR or LF characters".to_string(),
        );
        return Ok(None);
    }
    let request_timeout = match read_request_timeout(native_context, stream_context, option_label) {
        Ok(request_timeout) => request_timeout,
        Err(error_text) => {
            php_stream::log_wrapper_error(native_context, error_text);
            return Ok(None);
        }
    };
    let host_bytes = url_parts.host_part.clone().unwrap_or_default();
    let port_number = url_parts.port_part.unwrap_or(0);
    let mut opened_stream = match socket_transport::connect_transport(
        native_context,
        &transport_address,
        request_timeout,
        stream_context.cloned(),
    ) {
        Ok(resource_handle) => Some(resource_handle),
        Err(transport_failure) => {
            if let Some(error_text) = transport_failure.error_text {
                php_stream::log_wrapper_error(native_context, error_text);
            }
            None
        }
    };
    if let Some(resource_handle) = &opened_stream
        && let Some(php_stream) = PhpStream::find_resource_stream(resource_handle)
    {
        let (timeout_seconds, timeout_microseconds) = match request_timeout {
            Some(request_timeout) => (
                request_timeout.as_secs() as i64,
                i64::from(request_timeout.subsec_micros()),
            ),
            None => (-1, 0),
        };
        php_stream.set_user_timeout(native_context, timeout_seconds, timeout_microseconds);
    }
    if uses_proxy
        && uses_ssl
        && let Some(resource_handle) = opened_stream.take()
    {
        opened_stream = connect_through_proxy(
            native_context,
            resource_handle,
            stream_context,
            &host_bytes,
            port_number,
        );
    }
    let Some(resource_handle) = opened_stream else {
        return Ok(None);
    };
    let php_stream =
        PhpStream::find_resource_stream(&resource_handle).expect("the stream was just made");
    php_stream::notify_stream_context(
        native_context,
        stream_context,
        php_stream::NOTIFY_CONNECT,
        php_stream::NOTIFY_SEVERITY_INFO,
        None,
        0,
        0,
        0,
    );
    if is_header_init
        && let Some(redirect_value) = find_http_option(stream_context, "max_redirects")
    {
        redirect_limit = native_context.convert_to_int(&redirect_value);
    }
    let mut request_bytes = Vec::new();
    let mut has_custom_method = false;
    if let Some(method_bytes) = find_string_bytes(find_http_option(stream_context, "method"))
        && !method_bytes.is_empty()
        && (!is_redirected || keeps_method || method_bytes == b"GET" || method_bytes == b"HEAD")
    {
        has_custom_method = true;
        request_bytes.extend_from_slice(&method_bytes);
        request_bytes.push(b' ');
    }
    if !has_custom_method {
        request_bytes.extend_from_slice(b"GET ");
    }
    if uses_full_uri {
        request_bytes.extend_from_slice(path_bytes);
    } else {
        match url_parts.path_part.as_deref() {
            Some(url_path) if !url_path.is_empty() => request_bytes.extend_from_slice(url_path),
            _ => request_bytes.push(b'/'),
        }
        if let Some(query_bytes) = &url_parts.query_part {
            request_bytes.push(b'?');
            request_bytes.extend_from_slice(query_bytes);
        }
    }
    match find_http_option(stream_context, "protocol_version") {
        Some(version_value) => {
            let protocol_version = native_context.convert_to_float(&version_value);
            request_bytes.extend_from_slice(format!(" HTTP/{protocol_version:.1}\r\n").as_bytes());
        }
        None => request_bytes.extend_from_slice(b" HTTP/1.1\r\n"),
    }
    let mut header_flags = 0u32;
    let mut user_headers: Option<Vec<u8>> = None;
    if let Some(header_value) = find_http_option(stream_context, "header") {
        let joined_bytes = match header_value {
            PhpValue::Array(header_array) => {
                let mut joined_bytes = Vec::new();
                for (_, header_item) in header_array.iterate_entry_items() {
                    if let PhpValue::String(header_text) = header_item.resolve_reference() {
                        joined_bytes.extend_from_slice(header_text.get_byte_slice());
                        joined_bytes.extend_from_slice(b"\r\n");
                    }
                }
                Some(joined_bytes)
            }
            PhpValue::String(header_text) if !header_text.get_byte_slice().is_empty() => {
                Some(header_text.get_byte_slice().to_vec())
            }
            _ => None,
        };
        if let Some(joined_bytes) = joined_bytes {
            let mut header_bytes = trim_whitespace(&joined_bytes).to_vec();
            if !header_bytes.is_empty() {
                let mut lower_bytes = header_bytes.to_ascii_lowercase();
                if !is_header_init && !keeps_method {
                    strip_header(&mut header_bytes, &mut lower_bytes, b"content-length");
                    strip_header(&mut header_bytes, &mut lower_bytes, b"content-type");
                }
                if request_flags & STRIP_AUTH_FLAG != 0 {
                    strip_header(&mut header_bytes, &mut lower_bytes, b"authorization");
                    strip_header(&mut header_bytes, &mut lower_bytes, b"cookie");
                    if !uses_proxy {
                        strip_header(&mut header_bytes, &mut lower_bytes, b"proxy-authorization");
                    }
                }
                for (header_name, header_flag) in [
                    (&b"user-agent:"[..], USER_AGENT_HEADER),
                    (b"host:", HOST_HEADER),
                    (b"from:", FROM_HEADER),
                    (b"authorization:", AUTH_HEADER),
                    (b"content-length:", CONTENT_LENGTH_HEADER),
                    (b"content-type:", CONTENT_TYPE_HEADER),
                    (b"connection:", CONNECTION_HEADER),
                ] {
                    if has_header(&lower_bytes, header_name) {
                        header_flags |= header_flag;
                    }
                }
                if uses_proxy && uses_ssl {
                    remove_proxy_authorization(&mut header_bytes, &lower_bytes);
                }
                if !header_bytes.is_empty() {
                    user_headers = Some(header_bytes);
                }
            }
        }
    }
    if header_flags & AUTH_HEADER == 0
        && let Some(user_bytes) = &url_parts.user_part
    {
        let mut credential_bytes = decode_url_bytes(user_bytes, false);
        credential_bytes.push(b':');
        if let Some(pass_bytes) = &url_parts.pass_part {
            credential_bytes.extend_from_slice(&decode_url_bytes(pass_bytes, false));
        }
        request_bytes.extend_from_slice(b"Authorization: Basic ");
        request_bytes.extend_from_slice(&encode_base64_bytes(&credential_bytes));
        request_bytes.extend_from_slice(b"\r\n");
        php_stream::notify_stream_context(
            native_context,
            stream_context,
            php_stream::NOTIFY_AUTH_REQUIRED,
            php_stream::NOTIFY_SEVERITY_INFO,
            None,
            0,
            0,
            0,
        );
    }
    if header_flags & FROM_HEADER == 0
        && let Some(from_address) = native_context
            .read_ini_value("from")
            .filter(|from_address| !from_address.get_byte_slice().is_empty())
    {
        request_bytes.extend_from_slice(b"From: ");
        request_bytes.extend_from_slice(from_address.get_byte_slice());
        request_bytes.extend_from_slice(b"\r\n");
    }
    if header_flags & HOST_HEADER == 0 {
        request_bytes.extend_from_slice(b"Host: ");
        request_bytes.extend_from_slice(&host_bytes);
        if (uses_ssl && port_number != 443 && port_number != 0)
            || (!uses_ssl && port_number != 80 && port_number != 0)
        {
            request_bytes.extend_from_slice(format!(":{port_number}").as_bytes());
        }
        request_bytes.extend_from_slice(b"\r\n");
    }
    if header_flags & CONNECTION_HEADER == 0 {
        request_bytes.extend_from_slice(b"Connection: close\r\n");
    }
    let user_agent = match find_http_option(stream_context, "user_agent") {
        Some(PhpValue::String(agent_text)) => Some(agent_text.get_byte_slice().to_vec()),
        _ => native_context
            .read_ini_value("user_agent")
            .map(|agent_text| agent_text.get_byte_slice().to_vec())
            .filter(|agent_bytes| !agent_bytes.is_empty()),
    };
    if header_flags & USER_AGENT_HEADER == 0
        && let Some(user_agent) = user_agent
        && !user_agent.is_empty()
    {
        request_bytes.extend_from_slice(b"User-Agent: ");
        request_bytes.extend_from_slice(&user_agent);
        request_bytes.extend_from_slice(b"\r\n");
    }
    let content_bytes = if is_header_init || keeps_method {
        find_string_bytes(find_http_option(stream_context, "content"))
            .filter(|content_bytes| !content_bytes.is_empty())
    } else {
        None
    };
    if let Some(user_headers) = user_headers {
        if let Some(content_bytes) = &content_bytes
            && header_flags & CONTENT_LENGTH_HEADER == 0
        {
            request_bytes.extend_from_slice(
                format!("Content-Length: {}\r\n", content_bytes.len()).as_bytes(),
            );
            header_flags |= CONTENT_LENGTH_HEADER;
        }
        request_bytes.extend_from_slice(&user_headers);
        request_bytes.extend_from_slice(b"\r\n");
    }
    match &content_bytes {
        Some(content_bytes) => {
            if header_flags & CONTENT_LENGTH_HEADER == 0 {
                request_bytes.extend_from_slice(
                    format!("Content-Length: {}\r\n", content_bytes.len()).as_bytes(),
                );
            }
            if header_flags & CONTENT_TYPE_HEADER == 0 {
                request_bytes
                    .extend_from_slice(b"Content-Type: application/x-www-form-urlencoded\r\n");
                native_context.report_notice(
                    "Content-type not specified assuming application/x-www-form-urlencoded",
                );
            }
            request_bytes.extend_from_slice(b"\r\n");
            request_bytes.extend_from_slice(content_bytes);
        }
        None => request_bytes.extend_from_slice(b"\r\n"),
    }
    php_stream.write_bytes(native_context, &request_bytes);
    let headers_array = response_headers.get_or_insert_with(PhpArray::create_empty);
    let mut ignores_errors = false;
    let mut is_request_ok = false;
    let mut response_code;
    let mut status_line;
    let first_line = if php_stream.is_at_end(native_context) {
        None
    } else {
        php_stream.read_line(native_context, Some(STATUS_LINE_LIMIT - 1))
    };
    match first_line {
        Some(first_line) => {
            status_line = first_line;
            response_code = if status_line.len() > 9 {
                parse_leading_number(&status_line[9..])
            } else {
                0
            };
            if let Some(ignore_value) = find_http_option(stream_context, "ignore_errors") {
                ignores_errors = native_context.convert_to_bool(&ignore_value);
            }
            if ignores_errors || only_headers {
                is_request_ok = true;
            }
            if (100..200).contains(&response_code) && response_code != 101 {
                loop {
                    if php_stream.is_at_end(native_context) {
                        break;
                    }
                    let Some(next_line) =
                        php_stream.read_line(native_context, Some(STATUS_LINE_LIMIT - 1))
                    else {
                        break;
                    };
                    status_line = next_line;
                    if status_line.len() >= 6 && status_line[..6].eq_ignore_ascii_case(b"HTTP/1") {
                        break;
                    }
                }
                response_code = if status_line.len() > 9 {
                    parse_leading_number(&status_line[9..])
                } else {
                    0
                };
            }
            if (200..400).contains(&response_code) {
                is_request_ok = true;
            } else {
                php_stream::notify_stream_context(
                    native_context,
                    stream_context,
                    if response_code == 403 {
                        php_stream::NOTIFY_AUTH_RESULT
                    } else {
                        php_stream::NOTIFY_FAILURE
                    },
                    php_stream::NOTIFY_SEVERITY_ERROR,
                    Some(&status_line),
                    response_code,
                    0,
                    0,
                );
            }
            let mut kept_length = status_line.len();
            if status_line.last() == Some(&b'\n') {
                kept_length -= 1;
                if kept_length >= 1 && status_line[kept_length - 1] == b'\r' {
                    kept_length -= 1;
                }
            } else {
                // The rest of a long status line is dropped.
                php_stream.read_line(native_context, None);
            }
            let _ = headers_array.push_value(PhpValue::String(PhpString::from(
                &status_line[..kept_length],
            )));
        }
        None => {
            php_stream.close_stream(native_context);
            php_stream::log_wrapper_error(native_context, "HTTP request failed!".to_string());
            return Ok(None);
        }
    }
    let mut header_info = ResponseHeaderInfo {
        has_chunked_body: false,
        file_size: 0,
        has_error: false,
        follows_location: true,
        location_bytes: None,
    };
    let mut last_header: Option<Vec<u8>> = None;
    while !php_stream.is_at_end(native_context) {
        let Some(mut header_line) = php_stream.read_line(native_context, None) else {
            break;
        };
        let is_last_line = match header_line.first() {
            Some(b'\r') => {
                if header_line.get(1) != Some(&b'\n') {
                    php_stream.close_stream(native_context);
                    php_stream::log_wrapper_error(
                        native_context,
                        "HTTP invalid header name (cannot start with CR character)!".to_string(),
                    );
                    return Ok(None);
                }
                true
            }
            Some(b'\n') => true,
            _ => false,
        };
        if last_header.is_some() {
            let is_folded = parse_response_header(
                native_context,
                stream_context,
                &mut last_header,
                Some(&mut header_line),
                response_code,
                headers_array,
                &mut header_info,
            );
            if is_folded {
                continue;
            }
            if header_info.has_error {
                php_stream.close_stream(native_context);
                return Ok(None);
            }
        } else if !is_last_line {
            if matches!(header_line.first(), Some(b' ' | b'\t')) {
                php_stream.close_stream(native_context);
                php_stream::log_wrapper_error(
                    native_context,
                    "HTTP invalid response format (folding header at the start)!".to_string(),
                );
                return Ok(None);
            }
            trim_header_line(&mut header_line);
        }
        if is_last_line {
            break;
        }
        last_header = Some(header_line);
    }
    if last_header.is_some() {
        parse_response_header(
            native_context,
            stream_context,
            &mut last_header,
            None,
            response_code,
            headers_array,
            &mut header_info,
        );
    }
    let follows_redirect = header_info.location_bytes.is_some() && header_info.follows_location;
    if !is_request_ok || follows_redirect {
        if !header_info.follows_location
            || ((ignores_errors || only_headers) && redirect_limit <= 1)
        {
            return Ok(Some(finish_http_stream(
                native_context,
                &php_stream,
                resource_handle,
                &make_request_shape(
                    mode_bytes,
                    is_header_init,
                    response_headers,
                    header_info.file_size,
                ),
                header_info.has_chunked_body,
            )));
        }
        if let Some(location_bytes) = &header_info.location_bytes {
            php_stream::notify_stream_context(
                native_context,
                stream_context,
                php_stream::NOTIFY_REDIRECTED,
                php_stream::NOTIFY_SEVERITY_INFO,
                Some(location_bytes),
                0,
                0,
                0,
            );
        }
        php_stream.close_stream(native_context);
        let redirect_file_size = header_info.file_size;
        let Some(location_bytes) = header_info.location_bytes else {
            let mut failure_text = b"HTTP request failed! ".to_vec();
            failure_text.extend_from_slice(&status_line);
            php_stream::log_wrapper_error(
                native_context,
                String::from_utf8_lossy(&failure_text).into_owned(),
            );
            return Ok(None);
        };
        let new_path = make_redirect_path(&location_bytes, &url_parts, &scheme_bytes, uses_ssl);
        let shown_path = String::from_utf8_lossy(&new_path).into_owned();
        let Some(new_parts) = parse_url_bytes(&new_path) else {
            php_stream::log_wrapper_error(
                native_context,
                format!("Invalid redirect URL! {shown_path}"),
            );
            return Ok(None);
        };
        let default_port = if uses_ssl { 443 } else { 80 };
        let is_same_origin = match (
            &url_parts.scheme_part,
            &new_parts.scheme_part,
            &url_parts.host_part,
            &new_parts.host_part,
        ) {
            (Some(old_scheme), Some(new_scheme), Some(old_host), Some(new_host)) => {
                old_scheme.eq_ignore_ascii_case(new_scheme)
                    && old_host.eq_ignore_ascii_case(new_host)
                    && url_parts
                        .port_part
                        .filter(|port_number| *port_number != 0)
                        .unwrap_or(default_port)
                        == new_parts
                            .port_part
                            .filter(|port_number| *port_number != 0)
                            .unwrap_or(default_port)
            }
            _ => false,
        };
        if has_control_byte(new_parts.user_part.as_ref())
            || has_control_byte(new_parts.pass_part.as_ref())
            || has_control_byte(new_parts.path_part.as_ref())
        {
            php_stream::log_wrapper_error(
                native_context,
                format!("Invalid redirect URL! {shown_path}"),
            );
            return Ok(None);
        }
        let mut new_flags =
            REDIRECTED_FLAG | (request_flags & (STRIP_AUTH_FLAG | ONLY_HEADERS_FLAG));
        if !is_same_origin {
            new_flags |= STRIP_AUTH_FLAG;
        }
        if response_code == 307 || response_code == 308 {
            new_flags |= KEEP_METHOD_FLAG;
        }
        return run_http_request(
            native_context,
            HttpRequest {
                path_bytes: &new_path,
                mode_bytes,
                stream_context,
                request_flags: new_flags,
                option_label,
            },
            redirect_limit - 1,
            response_headers,
        )
        .inspect(|redirected_stream| {
            if let Some(resource_handle) = &redirected_stream
                && let Some(redirected_php_stream) =
                    PhpStream::find_resource_stream(resource_handle)
            {
                finish_http_stream(
                    native_context,
                    &redirected_php_stream,
                    resource_handle.clone(),
                    &make_request_shape(
                        mode_bytes,
                        is_header_init,
                        response_headers,
                        redirect_file_size,
                    ),
                    false,
                );
            }
        });
    }
    Ok(Some(finish_http_stream(
        native_context,
        &php_stream,
        resource_handle,
        &make_request_shape(
            mode_bytes,
            is_header_init,
            response_headers,
            header_info.file_size,
        ),
        header_info.has_chunked_body,
    )))
}

/// How the stream a request gives looks: its mode and, for the first
/// request, the headers as its `wrapperdata`.
struct RequestShape<'shape> {
    mode_bytes: &'shape [u8],
    wrapper_value: Option<PhpValue>,
    file_size: u64,
}

fn make_request_shape<'shape>(
    mode_bytes: &'shape [u8],
    is_header_init: bool,
    response_headers: &Option<PhpArray>,
    file_size: u64,
) -> RequestShape<'shape> {
    RequestShape {
        mode_bytes,
        file_size,
        wrapper_value: if is_header_init {
            response_headers.clone().map(PhpValue::Array)
        } else {
            None
        },
    }
}

/// The end of php-src's `php_stream_url_wrap_http_ex()` for a stream it
/// gives: the wrapper's look, and the `dechunk` filter for a chunked body.
fn finish_http_stream(
    native_context: &mut dyn NativeContext,
    php_stream: &Rc<PhpStream>,
    resource_handle: ResourceHandle,
    request_shape: &RequestShape<'_>,
    has_chunked_body: bool,
) -> ResourceHandle {
    php_stream.adopt_wrapper_stream(
        "http",
        request_shape.wrapper_value.clone(),
        request_shape.mode_bytes,
    );
    let stream_context = php_stream.get_context();
    php_stream::notify_progress_start(
        native_context,
        stream_context.as_ref(),
        request_shape.file_size as i64,
    );
    if has_chunked_body
        && let Some(dechunk_filter) =
            php_stream::create_stream_filter(native_context, b"dechunk", None)
    {
        php_stream.attach_stream_filter(native_context, &dechunk_filter, true, true);
    }
    // What the server sent past the headers counts at once.
    let buffered_count = php_stream.count_unread_bytes();
    if buffered_count > 0 {
        php_stream::notify_progress_step(
            native_context,
            stream_context.as_ref(),
            buffered_count as i64,
        );
    }
    resource_handle
}

/// The URL a `Location` header leads to (php-src makes a relative one
/// absolute against the request's URL).
fn make_redirect_path(
    location_bytes: &[u8],
    url_parts: &UrlPartSet,
    scheme_bytes: &[u8],
    uses_ssl: bool,
) -> Vec<u8> {
    let is_absolute = location_bytes.len() >= 8
        && [&b"http://"[..], b"https://", b"ftp://", b"ftps://"]
            .iter()
            .any(|scheme_prefix| starts_with_name(location_bytes, scheme_prefix));
    if is_absolute {
        return location_bytes.to_vec();
    }
    let location_path = if location_bytes.first() == Some(&b'/') {
        location_bytes.to_vec()
    } else {
        let mut location_path = Vec::new();
        match url_parts.path_part.as_deref() {
            Some(current_path) if location_bytes.len() > 1 => {
                match current_path
                    .iter()
                    .rposition(|path_byte| *path_byte == b'/')
                {
                    Some(slash_index) if slash_index > 0 => {
                        location_path.extend_from_slice(&current_path[..=slash_index]);
                        location_path.push(b'/');
                    }
                    _ => location_path.push(b'/'),
                }
            }
            _ => location_path.push(b'/'),
        }
        location_path.extend_from_slice(location_bytes);
        location_path
    };
    let port_number = url_parts.port_part.unwrap_or(0);
    let mut new_path = scheme_bytes.to_vec();
    new_path.extend_from_slice(b"://");
    new_path.extend_from_slice(url_parts.host_part.as_deref().unwrap_or_default());
    if (uses_ssl && port_number != 443) || (!uses_ssl && port_number != 80) {
        new_path.extend_from_slice(format!(":{port_number}").as_bytes());
    }
    new_path.extend_from_slice(&location_path);
    new_path
}

/// The removal of `Proxy-Authorization` from the user's headers when a
/// TLS request goes through a proxy (the proxy got it with `CONNECT`).
fn remove_proxy_authorization(header_bytes: &mut Vec<u8>, lower_bytes: &[u8]) {
    const HEADER_NAME: &[u8] = b"proxy-authorization:";
    let Some(found_index) = lower_bytes
        .windows(HEADER_NAME.len())
        .position(|window_bytes| window_bytes == HEADER_NAME)
    else {
        return;
    };
    if found_index != 0 && lower_bytes[found_index - 1] != b'\n' {
        return;
    }
    let mut start_index = found_index;
    let mut end_index = found_index + HEADER_NAME.len();
    while start_index > 0 && matches!(lower_bytes[start_index - 1], b' ' | b'\t') {
        start_index -= 1;
    }
    while end_index < lower_bytes.len() && !matches!(lower_bytes[end_index], b'\r' | b'\n') {
        end_index += 1;
    }
    while end_index < lower_bytes.len() && matches!(lower_bytes[end_index], b'\r' | b'\n') {
        end_index += 1;
    }
    if end_index >= lower_bytes.len() {
        while start_index > 0 && matches!(lower_bytes[start_index - 1], b'\r' | b'\n') {
            start_index -= 1;
        }
        header_bytes.truncate(start_index);
    } else {
        header_bytes.drain(start_index..end_index);
    }
}

/// An HTTPS request through a proxy: `CONNECT host:port`, then TLS over
/// the tunnel (php-src's `use_proxy && use_ssl` branch).
fn connect_through_proxy(
    native_context: &mut dyn NativeContext,
    resource_handle: ResourceHandle,
    stream_context: Option<&ResourceHandle>,
    host_bytes: &[u8],
    port_number: u16,
) -> Option<ResourceHandle> {
    let php_stream = PhpStream::find_resource_stream(&resource_handle)?;
    let context_payload =
        stream_context.and_then(|context_handle| context_handle.get_payload::<StreamContext>());
    let resets_peer_name = context_payload
        .as_ref()
        .is_some_and(|context_payload| context_payload.find_option(b"ssl", b"peer_name").is_none());
    if resets_peer_name && let Some(context_payload) = &context_payload {
        context_payload.set_option(
            b"ssl",
            b"peer_name",
            PhpValue::String(PhpString::from(host_bytes)),
        );
    }
    let mut connect_bytes = b"CONNECT ".to_vec();
    connect_bytes.extend_from_slice(host_bytes);
    connect_bytes.extend_from_slice(format!(":{port_number} HTTP/1.0\r\n").as_bytes());
    let authorization_line = match find_http_option(stream_context, "header") {
        Some(PhpValue::Array(header_array)) => {
            header_array
                .iterate_entry_items()
                .find_map(|(_, header_item)| match header_item.resolve_reference() {
                    PhpValue::String(header_text) => {
                        find_proxy_authorization(header_text.get_byte_slice())
                    }
                    _ => None,
                })
        }
        Some(PhpValue::String(header_text)) => {
            find_proxy_authorization(header_text.get_byte_slice())
        }
        _ => None,
    };
    if let Some(authorization_line) = authorization_line {
        connect_bytes.extend_from_slice(&authorization_line);
    }
    connect_bytes.extend_from_slice(b"\r\n");
    let mut is_connected =
        php_stream.write_bytes(native_context, &connect_bytes) == Some(connect_bytes.len());
    if is_connected {
        while let Some(response_line) = php_stream.read_line(native_context, Some(1022)) {
            if matches!(response_line.first(), None | Some(b'\n' | b'\r' | 0)) {
                break;
            }
        }
        is_connected = php_stream.setup_stream_crypto(native_context, 57, None) >= 0
            && php_stream.enable_stream_crypto(native_context, true) >= 0;
    }
    if resets_peer_name && let Some(context_payload) = &context_payload {
        context_payload.remove_option(b"ssl", b"peer_name");
    }
    if !is_connected {
        php_stream::log_wrapper_error(
            native_context,
            "Cannot connect to HTTPS server through proxy".to_string(),
        );
        php_stream.close_stream(native_context);
        return None;
    }
    Some(resource_handle)
}
