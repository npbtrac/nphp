//! The server API (php-src's SAPI): what the front end that runs a
//! script (the command line, or the built-in web server of `nphp -S`)
//! gives the request, and what the request answers.
//!
//! The front end fills a [`SapiRequest`]; the engine makes the request's
//! variables from it (`$argv`, `$_SERVER`, `$_GET`, `$_POST`, `$_COOKIE`,
//! `$_FILES`, `$_REQUEST`) and keeps it in the extensions' state
//! ([`SapiState`]), where `php://input`, `header()` and
//! `http_response_code()` find it. The response (status code and
//! headers) goes to a [`SapiResponse`] the front end shares, so the web
//! server can send it once the script has run.

use std::cell::RefCell;
use std::rc::Rc;

use nphp_runtime::{ArrayKey, PhpArray, PhpString, PhpValue};

/// A request, as the front end sees it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SapiRequest {
    /// `php_sapi_name()`: `cli`, or `cli-server` for `nphp -S`.
    pub sapi_name: String,
    /// `$argv`: the script, then its arguments (empty for a web request).
    pub argv_items: Vec<Vec<u8>>,
    /// `$_SERVER`, in order: the command line's environment and the
    /// script's names, or a web request's CGI variables.
    pub server_variable_items: Vec<(Vec<u8>, Vec<u8>)>,
    /// The query string, for `$_GET`.
    pub query_string: Vec<u8>,
    /// The `Cookie` header, for `$_COOKIE`.
    pub cookie_header: Vec<u8>,
    /// The `Content-Type` header, which says how to read the body.
    pub content_type: Vec<u8>,
    /// The request's method (`GET`, `POST`, ...); empty on the command line.
    pub request_method: Vec<u8>,
    /// The request body: `php://input`, `$_POST` and `$_FILES`.
    pub request_body: Vec<u8>,
    /// Where uploaded files are written (`upload_tmp_dir`, or the system's
    /// temporary folder).
    pub upload_dir: Option<Vec<u8>>,
    /// The request's headers, names as the server API gives them
    /// (`apache_request_headers()`, `getallheaders()`).
    pub request_header_items: Vec<(Vec<u8>, Vec<u8>)>,
    /// The server API's own variables, which `getenv()` reads before the
    /// environment (php-src's `sapi_getenv()`: a FastCGI request's
    /// parameters).
    pub sapi_environment_items: Vec<(Vec<u8>, Vec<u8>)>,
    /// The environment the request sees (`getenv()`, `$_ENV`), when it
    /// isn't the process's own: a server worker's (php-fpm clears it,
    /// `clear_env`). Then `putenv()` changes only the request's copy,
    /// which goes when the request ends; the process's environment is
    /// shared by every worker thread.
    pub process_environment_items: Option<Vec<(Vec<u8>, Vec<u8>)>>,
}

impl SapiRequest {
    /// Whether this request comes from the command line (`$argv`, no
    /// headers).
    pub fn is_command_line(&self) -> bool {
        self.sapi_name == "cli"
    }
}

/// What the front end that serves a request over a connection offers the
/// script: `fastcgi_finish_request()`, `connection_aborted()` and
/// `ignore_user_abort()`.
pub trait SapiConnection {
    /// php-src's `fcgi_end()` and `fcgi_close()`: the response (headers
    /// and what was written) is sent and ended; later output goes
    /// nowhere. False when it was already ended.
    fn finish_response(&self) -> bool;

    /// Whether writing to the client failed (php-src's
    /// `PG(connection_status) & PHP_CONNECTION_ABORTED`).
    fn is_connection_aborted(&self) -> bool;

    /// `ignore_user_abort()`: whether the script goes on when the client
    /// has gone away (else it stops at the next write).
    fn set_ignore_user_abort(&self, is_ignored: bool);

    /// php-src's `sapi_flush()` (`flush()`): the headers and the output
    /// waiting go to the client now.
    fn flush_response(&self) {}

    /// php-src's `sapi_module.log_message`: an error logged with
    /// `log_errors` and no `error_log` (php-fpm sends it to the web server
    /// as `PHP message: ...` on the FastCGI error stream).
    fn write_log_message(&self, _message_text: &str) {}
}

/// A request's connection, if its front end has one.
#[derive(Clone, Default)]
pub struct SapiConnectionHandle(pub Option<Rc<dyn SapiConnection>>);

impl std::fmt::Debug for SapiConnectionHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "SapiConnectionHandle({})",
            if self.0.is_some() {
                "connected"
            } else {
                "none"
            }
        )
    }
}

impl PartialEq for SapiConnectionHandle {
    fn eq(&self, other_handle: &Self) -> bool {
        match (&self.0, &other_handle.0) {
            (Some(own_connection), Some(other_connection)) => {
                Rc::ptr_eq(own_connection, other_connection)
            }
            (None, None) => true,
            _ => false,
        }
    }
}

impl Eq for SapiConnectionHandle {}

/// The response of a request: what `header()`, `setcookie()` and
/// `http_response_code()` set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SapiResponse {
    /// `http_response_code()`, when set.
    pub response_code: Option<i64>,
    /// A status line set with `header("HTTP/1.1 404 Not Found")` (php-src's
    /// `http_status_line`), until the code changes again.
    pub status_line: Option<Vec<u8>>,
    /// The headers, in order, as `Name: value`.
    pub header_items: Vec<Vec<u8>>,
    /// The files this request's upload created and `move_uploaded_file()`
    /// has not moved away yet (deleted when the request ends).
    pub uploaded_path_items: Vec<Vec<u8>>,
    /// Whether the front end has sent the headers (php-src's
    /// `SG(headers_sent)`): set when output reached it, or at `flush()`.
    pub are_headers_sent: bool,
    /// The connection the response goes to, for the front ends that
    /// stream it (`nphp fpm`).
    pub sapi_connection: SapiConnectionHandle,
}

/// The request and its response, in the extensions' state.
#[derive(Debug, Clone)]
pub struct SapiState {
    pub sapi_request: Rc<SapiRequest>,
    pub sapi_response: Rc<RefCell<SapiResponse>>,
}

impl Default for SapiState {
    fn default() -> Self {
        Self {
            sapi_request: Rc::new(SapiRequest {
                sapi_name: "cli".to_string(),
                ..SapiRequest::default()
            }),
            sapi_response: Rc::default(),
        }
    }
}

/// The deepest `a[b][c]...` nesting a request variable may have
/// (`max_input_nesting_level`).
pub const MAX_INPUT_NESTING_LEVEL: usize = 64;

/// php-src's `php_register_variable_ex()`: `a[b][]=1` becomes nested
/// arrays; spaces and dots in the base name become `_`.
pub fn register_query_variable(
    target_array: &mut PhpArray,
    raw_name: &[u8],
    variable_value: PhpValue,
) {
    // The name ends at a NUL byte, as in C.
    let raw_name = &raw_name[..raw_name
        .iter()
        .position(|name_byte| *name_byte == 0)
        .unwrap_or(raw_name.len())];
    let mut name_bytes: Vec<u8> = raw_name
        .iter()
        .copied()
        .skip_while(|name_byte| *name_byte == b' ')
        .collect();
    let mut bracket_index = None;
    for (byte_index, name_byte) in name_bytes.iter_mut().enumerate() {
        if *name_byte == b' ' || *name_byte == b'.' {
            *name_byte = b'_';
        } else if *name_byte == b'[' {
            bracket_index = Some(byte_index);
            break;
        }
    }
    let base_length = bracket_index.unwrap_or(name_bytes.len());
    if base_length == 0 {
        return;
    }
    let mut index_items: Vec<Option<Vec<u8>>> = vec![Some(name_bytes[..base_length].to_vec())];
    if let Some(mut bracket_index) = bracket_index {
        loop {
            if index_items.len() > MAX_INPUT_NESTING_LEVEL {
                return;
            }
            let mut index_start = bracket_index + 1;
            let content_start = index_start;
            if name_bytes
                .get(index_start)
                .is_some_and(|index_byte| index_byte.is_ascii_whitespace())
            {
                index_start += 1;
            }
            if name_bytes.get(index_start) == Some(&b']') {
                index_items.push(None);
                bracket_index = index_start;
            } else {
                match name_bytes[index_start.min(name_bytes.len())..]
                    .iter()
                    .position(|index_byte| *index_byte == b']')
                {
                    Some(close_offset) => {
                        let close_index = index_start + close_offset;
                        index_items.push(Some(name_bytes[content_start..close_index].to_vec()));
                        bracket_index = close_index;
                    }
                    None => {
                        // Not an index: the `[` and what follows stay in the
                        // name, with ` `, `.` and `[` as `_`.
                        let mut last_name = index_items.pop().flatten().unwrap_or_default();
                        last_name.push(b'_');
                        last_name.extend(name_bytes[content_start..].iter().map(|index_byte| {
                            if matches!(index_byte, b' ' | b'.' | b'[') {
                                b'_'
                            } else {
                                *index_byte
                            }
                        }));
                        index_items.push(Some(last_name));
                        break;
                    }
                }
            }
            if name_bytes.get(bracket_index + 1) == Some(&b'[') {
                bracket_index += 1;
            } else {
                break;
            }
        }
    }
    insert_query_path(target_array, &index_items, variable_value);
}

/// Stores `variable_value` at the path of keys (`None` appends).
fn insert_query_path(
    target_array: &mut PhpArray,
    index_items: &[Option<Vec<u8>>],
    variable_value: PhpValue,
) {
    let Some((first_index, rest_items)) = index_items.split_first() else {
        return;
    };
    if rest_items.is_empty() {
        match first_index {
            Some(index_bytes) => {
                target_array.set_value(make_array_key(index_bytes), variable_value)
            }
            None => {
                let _ = target_array.push_value(variable_value);
            }
        }
        return;
    }
    let array_key = match first_index {
        Some(index_bytes) => make_array_key(index_bytes),
        None => {
            let Ok(new_index) = target_array.push_value(PhpValue::Array(PhpArray::create_empty()))
            else {
                return;
            };
            ArrayKey::Int(new_index)
        }
    };
    let mut nested_array = match target_array.get_value(&array_key) {
        Some(PhpValue::Array(nested_array)) => nested_array.clone(),
        _ => PhpArray::create_empty(),
    };
    // Taken out and put back, so the nested array isn't shared.
    target_array.set_value(array_key.clone(), PhpValue::Null);
    insert_query_path(&mut nested_array, rest_items, variable_value);
    target_array.set_value(array_key, PhpValue::Array(nested_array));
}

/// An array key as PHP makes it from a request variable's name: a
/// decimal integer string becomes an integer.
pub fn make_array_key(key_bytes: &[u8]) -> ArrayKey {
    ArrayKey::create_from_string(PhpString::from(key_bytes))
}

/// Decodes `%XX` escapes, and `+` as a space (`urldecode()`).
pub fn decode_form_bytes(encoded_bytes: &[u8]) -> Vec<u8> {
    let mut decoded_bytes = Vec::with_capacity(encoded_bytes.len());
    let mut byte_index = 0;
    while byte_index < encoded_bytes.len() {
        let current_byte = encoded_bytes[byte_index];
        if current_byte == b'+' {
            decoded_bytes.push(b' ');
        } else if current_byte == b'%'
            && byte_index + 2 < encoded_bytes.len()
            && let (Some(high_digit), Some(low_digit)) = (
                read_hex_digit(encoded_bytes[byte_index + 1]),
                read_hex_digit(encoded_bytes[byte_index + 2]),
            )
        {
            decoded_bytes.push(high_digit * 16 + low_digit);
            byte_index += 2;
        } else {
            decoded_bytes.push(current_byte);
        }
        byte_index += 1;
    }
    decoded_bytes
}

fn read_hex_digit(digit_byte: u8) -> Option<u8> {
    (digit_byte as char)
        .to_digit(16)
        .map(|digit_value| digit_value as u8)
}

/// php-src's `php_default_treat_data()` for a query string, or its
/// `add_post_vars()` for an `application/x-www-form-urlencoded` body
/// (`is_post_body`): `name=value` pairs split at any of
/// `separator_bytes`. True when there were more than `max_input_vars`
/// (the rest are dropped; a body keeps the one that passed the limit, as
/// php-src counts after adding it).
pub fn parse_form_data(
    target_array: &mut PhpArray,
    form_bytes: &[u8],
    separator_bytes: &[u8],
    max_input_vars: usize,
    is_post_body: bool,
) -> bool {
    let mut variable_count = 0;
    for pair_bytes in form_bytes.split(|form_byte| separator_bytes.contains(form_byte)) {
        if pair_bytes.is_empty() {
            continue;
        }
        let (name_bytes, value_bytes) = match pair_bytes
            .iter()
            .position(|pair_byte| *pair_byte == b'=')
        {
            Some(equals_index) => (&pair_bytes[..equals_index], &pair_bytes[equals_index + 1..]),
            None => (pair_bytes, &b""[..]),
        };
        variable_count += 1;
        if !is_post_body && variable_count > max_input_vars {
            return true;
        }
        let decoded_name = decode_form_bytes(name_bytes);
        let decoded_value = decode_form_bytes(value_bytes);
        register_query_variable(
            target_array,
            &decoded_name,
            PhpValue::String(PhpString::from(decoded_value)),
        );
        if is_post_body && variable_count > max_input_vars {
            return true;
        }
    }
    false
}

/// php-src's cookie parsing (`php_default_treat_data()` with
/// `PARSE_COOKIE`): pairs split at `;` (and `,`), names trimmed, and the
/// first cookie of a name wins.
pub fn parse_cookie_header(target_array: &mut PhpArray, cookie_bytes: &[u8]) {
    for pair_bytes in cookie_bytes.split(|cookie_byte| *cookie_byte == b';') {
        let pair_bytes = trim_leading_space(pair_bytes);
        if pair_bytes.is_empty() {
            continue;
        }
        let (name_bytes, value_bytes) = match pair_bytes
            .iter()
            .position(|pair_byte| *pair_byte == b'=')
        {
            Some(equals_index) => (&pair_bytes[..equals_index], &pair_bytes[equals_index + 1..]),
            None => (pair_bytes, &b""[..]),
        };
        let decoded_name = decode_form_bytes(name_bytes);
        // The first cookie of a name wins.
        let mut probe_array = PhpArray::create_empty();
        register_query_variable(&mut probe_array, &decoded_name, PhpValue::Null);
        if let Some((probe_key, _)) = probe_array.iterate_entry_items().next()
            && target_array.get_value(&probe_key).is_some()
            && !decoded_name.contains(&b'[')
        {
            continue;
        }
        let decoded_value = decode_form_bytes(value_bytes);
        register_query_variable(
            target_array,
            &decoded_name,
            PhpValue::String(PhpString::from(decoded_value)),
        );
    }
}

fn trim_leading_space(text_bytes: &[u8]) -> &[u8] {
    let start_index = text_bytes
        .iter()
        .position(|text_byte| !matches!(text_byte, b' ' | b'\t' | b'\r' | b'\n'))
        .unwrap_or(text_bytes.len());
    &text_bytes[start_index..]
}

/// One uploaded file of a `multipart/form-data` body.
pub struct UploadedFile {
    pub field_name: Vec<u8>,
    pub file_name: Vec<u8>,
    pub mime_type: Vec<u8>,
    pub content_bytes: Vec<u8>,
}

/// The parts of a `multipart/form-data` body (php-src's `rfc1867.c`):
/// the plain fields go to `post_array`, the files are returned.
pub fn parse_multipart_body(
    post_array: &mut PhpArray,
    body_bytes: &[u8],
    content_type: &[u8],
) -> Vec<UploadedFile> {
    let mut uploaded_items = Vec::new();
    let Some(boundary_bytes) = find_boundary(content_type) else {
        return uploaded_items;
    };
    let mut delimiter_bytes = b"--".to_vec();
    delimiter_bytes.extend_from_slice(&boundary_bytes);
    let mut part_start = match find_bytes(body_bytes, &delimiter_bytes, 0) {
        Some(found_index) => found_index + delimiter_bytes.len(),
        None => return uploaded_items,
    };
    loop {
        // After the delimiter: `--` ends the body, else a line break.
        if body_bytes[part_start..].starts_with(b"--") {
            break;
        }
        part_start = skip_line_break(body_bytes, part_start);
        let Some(header_end) = find_bytes(body_bytes, b"\r\n\r\n", part_start)
            .map(|found_index| (found_index, 4))
            .or_else(|| {
                find_bytes(body_bytes, b"\n\n", part_start).map(|found_index| (found_index, 2))
            })
        else {
            break;
        };
        let header_bytes = &body_bytes[part_start..header_end.0];
        let content_start = header_end.0 + header_end.1;
        let mut next_delimiter = b"\r\n".to_vec();
        next_delimiter.extend_from_slice(&delimiter_bytes);
        let (content_end, next_start) = match find_bytes(body_bytes, &next_delimiter, content_start)
        {
            Some(found_index) => (found_index, found_index + next_delimiter.len()),
            None => match find_bytes(body_bytes, &delimiter_bytes, content_start) {
                Some(found_index) => (found_index, found_index + delimiter_bytes.len()),
                None => break,
            },
        };
        let content_bytes = &body_bytes[content_start..content_end];
        let mut field_name = None;
        let mut file_name = None;
        let mut mime_type = Vec::new();
        for header_line in header_bytes.split(|header_byte| *header_byte == b'\n') {
            let header_line = header_line.strip_suffix(b"\r").unwrap_or(header_line);
            let Some(colon_index) = header_line.iter().position(|line_byte| *line_byte == b':')
            else {
                continue;
            };
            let header_name = header_line[..colon_index].to_ascii_lowercase();
            let header_value = trim_leading_space(&header_line[colon_index + 1..]);
            if header_name == b"content-disposition" {
                field_name = read_disposition_parameter(header_value, b"name");
                file_name = read_disposition_parameter(header_value, b"filename");
            } else if header_name == b"content-type" {
                mime_type = header_value.to_vec();
            }
        }
        if let Some(field_name) = field_name {
            match file_name {
                Some(file_name) => uploaded_items.push(UploadedFile {
                    field_name,
                    file_name: strip_file_path(&file_name),
                    mime_type,
                    content_bytes: content_bytes.to_vec(),
                }),
                None => register_query_variable(
                    post_array,
                    &field_name,
                    PhpValue::String(PhpString::from(content_bytes)),
                ),
            }
        }
        part_start = next_start;
        if part_start >= body_bytes.len() {
            break;
        }
    }
    uploaded_items
}

/// A file name without the folders the browser may send.
fn strip_file_path(file_name: &[u8]) -> Vec<u8> {
    let start_index = file_name
        .iter()
        .rposition(|name_byte| *name_byte == b'/' || *name_byte == b'\\')
        .map_or(0, |slash_index| slash_index + 1);
    file_name[start_index..].to_vec()
}

fn skip_line_break(body_bytes: &[u8], mut byte_index: usize) -> usize {
    if body_bytes.get(byte_index) == Some(&b'\r') {
        byte_index += 1;
    }
    if body_bytes.get(byte_index) == Some(&b'\n') {
        byte_index += 1;
    }
    byte_index
}

/// The `boundary=` parameter of a content type.
fn find_boundary(content_type: &[u8]) -> Option<Vec<u8>> {
    let lower_type = content_type.to_ascii_lowercase();
    let parameter_index = find_bytes(&lower_type, b"boundary=", 0)?;
    let mut boundary_bytes = &content_type[parameter_index + 9..];
    if let Some(quoted_rest) = boundary_bytes.strip_prefix(b"\"") {
        let quote_end = quoted_rest
            .iter()
            .position(|boundary_byte| *boundary_byte == b'"')
            .unwrap_or(quoted_rest.len());
        boundary_bytes = &quoted_rest[..quote_end];
    } else if let Some(end_index) = boundary_bytes
        .iter()
        .position(|boundary_byte| *boundary_byte == b';' || *boundary_byte == b',')
    {
        boundary_bytes = &boundary_bytes[..end_index];
    }
    (!boundary_bytes.is_empty()).then(|| boundary_bytes.to_vec())
}

/// A parameter of a `Content-Disposition` header (`name="x"`).
fn read_disposition_parameter(header_value: &[u8], parameter_name: &[u8]) -> Option<Vec<u8>> {
    for parameter_part in header_value.split(|header_byte| *header_byte == b';') {
        let parameter_part = trim_leading_space(parameter_part);
        let Some(equals_index) = parameter_part
            .iter()
            .position(|part_byte| *part_byte == b'=')
        else {
            continue;
        };
        if !parameter_part[..equals_index]
            .trim_ascii()
            .eq_ignore_ascii_case(parameter_name)
        {
            continue;
        }
        let raw_value = parameter_part[equals_index + 1..].trim_ascii();
        let parameter_value = raw_value
            .strip_prefix(b"\"")
            .and_then(|quoted_rest| quoted_rest.strip_suffix(b"\""))
            .unwrap_or(raw_value);
        return Some(parameter_value.to_vec());
    }
    None
}

/// Where `needle_bytes` first is in `haystack_bytes` at or after
/// `start_index`.
pub fn find_bytes(haystack_bytes: &[u8], needle_bytes: &[u8], start_index: usize) -> Option<usize> {
    if needle_bytes.is_empty() || start_index > haystack_bytes.len() {
        return None;
    }
    haystack_bytes[start_index..]
        .windows(needle_bytes.len())
        .position(|window_bytes| window_bytes == needle_bytes)
        .map(|found_offset| start_index + found_offset)
}
