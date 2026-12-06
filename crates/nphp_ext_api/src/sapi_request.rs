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
/// (`max_input_nesting_level`'s default).
pub const MAX_INPUT_NESTING_LEVEL: usize = 64;

/// How request variables are registered (php-src's
/// `php_register_variable_ex()` reads these from its globals).
#[derive(Debug, Clone, Copy)]
pub struct VariableRegistration {
    /// `max_input_nesting_level`.
    pub max_nesting_level: usize,
    /// `$_COOKIE`: a second plain variable of a name doesn't replace the
    /// first (the more specific cookie comes first).
    pub is_keeping_first: bool,
}

impl Default for VariableRegistration {
    fn default() -> Self {
        Self {
            max_nesting_level: MAX_INPUT_NESTING_LEVEL,
            is_keeping_first: false,
        }
    }
}

/// What registering one variable did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterOutcome {
    Registered,
    /// Not registered: an empty name, a forbidden `__Host-`/`__Secure-`
    /// name, or a cookie already set.
    Dropped,
    /// Nested deeper than `max_input_nesting_level`: the variable (its
    /// whole base name) is removed, and php-src warns when
    /// `display_errors` is off.
    NestingExceeded,
}

/// The warning php-src gives (only with `display_errors` off) for a
/// variable nested too deep.
pub fn format_nesting_warning(max_nesting_level: usize) -> String {
    format!(
        "Input variable nesting level exceeded {max_nesting_level}. To increase the limit change max_input_nesting_level in php.ini."
    )
}

/// php-src's `php_register_variable_ex()`: `a[b][]=1` becomes nested
/// arrays; spaces and dots in the base name become `_`.
pub fn register_query_variable(
    target_array: &mut PhpArray,
    raw_name: &[u8],
    variable_value: PhpValue,
) {
    register_request_variable(
        target_array,
        raw_name,
        variable_value,
        &VariableRegistration::default(),
    );
}

/// php-src's `php_is_forbidden_variable_name()`: a name that mangling made
/// start with `__Host-` or `__Secure-` (cookie prefixes a browser
/// guarantees) is dropped.
fn is_forbidden_variable_name(index_bytes: &[u8], original_name: &[u8]) -> bool {
    [&b"__Host-"[..], &b"__Secure-"[..]]
        .iter()
        .any(|prefix_bytes| {
            index_bytes.starts_with(prefix_bytes) && !original_name.starts_with(prefix_bytes)
        })
}

/// [`register_query_variable`] with the request's settings.
pub fn register_request_variable(
    target_array: &mut PhpArray,
    raw_name: &[u8],
    variable_value: PhpValue,
    variable_registration: &VariableRegistration,
) -> RegisterOutcome {
    // The name ends at a NUL byte, as in C.
    let raw_name = &raw_name[..raw_name
        .iter()
        .position(|name_byte| *name_byte == 0)
        .unwrap_or(raw_name.len())];
    // Leading spaces are ignored.
    let original_name: &[u8] = &raw_name[raw_name
        .iter()
        .position(|name_byte| *name_byte != b' ')
        .unwrap_or(raw_name.len())..];
    let mut name_bytes: Vec<u8> = original_name.to_vec();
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
        return RegisterOutcome::Dropped;
    }
    let base_name = name_bytes[..base_length].to_vec();
    let mut index_items: Vec<Option<Vec<u8>>> = vec![Some(base_name.clone())];
    if let Some(mut bracket_index) = bracket_index {
        loop {
            if index_items.len() > variable_registration.max_nesting_level {
                // php-src removes the whole variable.
                target_array.remove_value(&make_array_key(&base_name));
                return RegisterOutcome::NestingExceeded;
            }
            let mut index_start = bracket_index + 1;
            let content_start = index_start;
            if name_bytes
                .get(index_start)
                .is_some_and(|index_byte| is_c_space(*index_byte))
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
                    None if index_items.len() > 1 => {
                        // Not an index after an index: php-src's C string
                        // of the previous index ends at its `]`, so the
                        // rest is lost (`a[b][c` is `a[b]`).
                        break;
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
    // php-src checks every named level as it walks down; a level it
    // drops leaves the levels above it made (as empty arrays).
    let forbidden_level = index_items.iter().position(|index_item| {
        index_item
            .as_deref()
            .is_some_and(|index_bytes| is_forbidden_variable_name(index_bytes, original_name))
    });
    if let Some(forbidden_level) = forbidden_level {
        if forbidden_level > 0 {
            let mut parent_items = index_items[..forbidden_level].to_vec();
            parent_items.push(None);
            insert_query_path(target_array, &parent_items, None);
        }
        return RegisterOutcome::Dropped;
    }
    if variable_registration.is_keeping_first
        && index_items.len() == 1
        && let Some(Some(index_bytes)) = index_items.first()
        && target_array
            .get_value(&make_array_key(index_bytes))
            .is_some()
    {
        return RegisterOutcome::Dropped;
    }
    insert_query_path(target_array, &index_items, Some(variable_value));
    RegisterOutcome::Registered
}

/// C's `isspace()`: space, `\t`, `\n`, `\v`, `\f`, `\r`.
fn is_c_space(text_byte: u8) -> bool {
    matches!(text_byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// Stores `variable_value` at the path of keys (`None` appends). With no
/// value, only the arrays down to the last level are made (the last key,
/// `None`, is not added).
fn insert_query_path(
    target_array: &mut PhpArray,
    index_items: &[Option<Vec<u8>>],
    variable_value: Option<PhpValue>,
) {
    let Some((first_index, rest_items)) = index_items.split_first() else {
        return;
    };
    if rest_items.is_empty() {
        let Some(variable_value) = variable_value else {
            return;
        };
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

/// What reading a query string, a form body or cookies found, for the
/// warnings php-src gives.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FormParseOutcome {
    /// More than `max_input_vars` (the rest were dropped).
    pub is_over_limit: bool,
    /// How many variables were nested deeper than
    /// `max_input_nesting_level`.
    pub nesting_exceeded_count: usize,
}

/// php-src's `php_default_treat_data()` for a query string (and
/// `parse_str()`), or its `add_post_vars()` for an
/// `application/x-www-form-urlencoded` body (`is_post_body`).
///
/// A query string is split at any of `separator_bytes` (empty pieces
/// skipped, as `strtok()` does) and keeps the first `max_input_vars`
/// variables; a body is split at `&` only, every piece counts (empty ones
/// too), and the one that passes the limit is kept, as php-src counts
/// after adding it.
pub fn parse_form_data(
    target_array: &mut PhpArray,
    form_bytes: &[u8],
    separator_bytes: &[u8],
    max_input_vars: usize,
    is_post_body: bool,
    variable_registration: &VariableRegistration,
) -> FormParseOutcome {
    let mut parse_outcome = FormParseOutcome::default();
    let mut variable_count = 0usize;
    let piece_items: Vec<&[u8]> = if is_post_body {
        let mut piece_items: Vec<&[u8]> =
            form_bytes.split(|form_byte| *form_byte == b'&').collect();
        // Nothing after a last `&`.
        if piece_items
            .last()
            .is_some_and(|last_piece| last_piece.is_empty())
        {
            piece_items.pop();
        }
        piece_items
    } else {
        form_bytes
            .split(|form_byte| separator_bytes.contains(form_byte))
            .filter(|piece_bytes| !piece_bytes.is_empty())
            .collect()
    };
    for pair_bytes in piece_items {
        let (name_bytes, value_bytes) = match pair_bytes
            .iter()
            .position(|pair_byte| *pair_byte == b'=')
        {
            Some(equals_index) => (&pair_bytes[..equals_index], &pair_bytes[equals_index + 1..]),
            None => (pair_bytes, &b""[..]),
        };
        variable_count += 1;
        if !is_post_body && variable_count > max_input_vars {
            parse_outcome.is_over_limit = true;
            return parse_outcome;
        }
        let decoded_name = decode_form_bytes(name_bytes);
        let decoded_value = decode_form_bytes(value_bytes);
        let register_outcome = register_request_variable(
            target_array,
            &decoded_name,
            PhpValue::String(PhpString::from(decoded_value)),
            variable_registration,
        );
        if register_outcome == RegisterOutcome::NestingExceeded {
            parse_outcome.nesting_exceeded_count += 1;
        }
        if is_post_body && variable_count > max_input_vars {
            parse_outcome.is_over_limit = true;
            return parse_outcome;
        }
    }
    parse_outcome
}

/// php-src's cookie parsing (`php_default_treat_data()` with
/// `PARSE_COOKIE`): pairs split at `;`, names without their leading
/// white space and not decoded, values `%`-decoded (a `+` stays), the
/// first cookie of a name wins, and they count against `max_input_vars`.
pub fn parse_cookie_header(
    target_array: &mut PhpArray,
    cookie_bytes: &[u8],
    max_input_vars: usize,
    max_nesting_level: usize,
) -> FormParseOutcome {
    let mut parse_outcome = FormParseOutcome::default();
    let variable_registration = VariableRegistration {
        max_nesting_level,
        is_keeping_first: true,
    };
    let mut variable_count = 0usize;
    for pair_bytes in cookie_bytes.split(|cookie_byte| *cookie_byte == b';') {
        let pair_bytes = &pair_bytes[pair_bytes
            .iter()
            .position(|pair_byte| !is_c_space(*pair_byte))
            .unwrap_or(pair_bytes.len())..];
        if pair_bytes.is_empty() || pair_bytes[0] == b'=' {
            continue;
        }
        variable_count += 1;
        if variable_count > max_input_vars {
            parse_outcome.is_over_limit = true;
            return parse_outcome;
        }
        let (name_bytes, value_bytes) = match pair_bytes
            .iter()
            .position(|pair_byte| *pair_byte == b'=')
        {
            Some(equals_index) => (&pair_bytes[..equals_index], &pair_bytes[equals_index + 1..]),
            None => (pair_bytes, &b""[..]),
        };
        let decoded_value = decode_raw_url_bytes(value_bytes);
        let register_outcome = register_request_variable(
            target_array,
            name_bytes,
            PhpValue::String(PhpString::from(decoded_value)),
            &variable_registration,
        );
        if register_outcome == RegisterOutcome::NestingExceeded {
            parse_outcome.nesting_exceeded_count += 1;
        }
    }
    parse_outcome
}

/// `rawurldecode()`: `%XX` escapes only.
pub fn decode_raw_url_bytes(encoded_bytes: &[u8]) -> Vec<u8> {
    let mut decoded_bytes = Vec::with_capacity(encoded_bytes.len());
    let mut byte_index = 0;
    while byte_index < encoded_bytes.len() {
        let current_byte = encoded_bytes[byte_index];
        if current_byte == b'%'
            && byte_index + 2 < encoded_bytes.len()
            && let (Some(high_digit), Some(low_digit)) = (
                read_hex_digit(encoded_bytes[byte_index + 1]),
                read_hex_digit(encoded_bytes[byte_index + 2]),
            )
        {
            decoded_bytes.push(high_digit * 16 + low_digit);
            byte_index += 3;
            continue;
        }
        decoded_bytes.push(current_byte);
        byte_index += 1;
    }
    decoded_bytes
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

/// One part of a `multipart/form-data` body, as php-src's `rfc1867.c`
/// reads it.
pub struct MultipartPart {
    /// Whether the part has a `Content-Disposition` header (a part
    /// without one is skipped, and doesn't count against
    /// `max_multipart_body_parts`).
    pub has_disposition: bool,
    /// The disposition's `name`.
    pub field_name: Option<Vec<u8>>,
    /// The disposition's `filename`, without the folders: the part is a
    /// file.
    pub file_name: Option<Vec<u8>>,
    pub mime_type: Vec<u8>,
    pub content_bytes: Vec<u8>,
}

/// The limits a `multipart/form-data` body is read with (php-src's
/// `rfc1867.c`; `request_parse_body()`'s `$options` may change them).
#[derive(Debug, Clone, Copy)]
pub struct MultipartLimit {
    /// `file_uploads`.
    pub is_upload_on: bool,
    /// `upload_max_filesize` (0: no limit).
    pub upload_max_filesize: i64,
    /// `max_file_uploads`.
    pub max_file_uploads: i64,
    /// `max_multipart_body_parts` (negative: `max_input_vars` plus
    /// `max_file_uploads`).
    pub max_multipart_body_parts: i64,
    /// `max_input_vars`.
    pub max_input_vars: i64,
    pub variable_registration: VariableRegistration,
}

/// What reading a `multipart/form-data` body found.
#[derive(Default)]
pub struct MultipartForm {
    /// The files, each with its upload error code (0,
    /// `UPLOAD_ERR_INI_SIZE`, `UPLOAD_ERR_FORM_SIZE`,
    /// `UPLOAD_ERR_NO_FILE`).
    pub uploaded_items: Vec<(UploadedFile, i64)>,
    /// php-src's warnings (`EMIT_WARNING_OR_ERROR()`), in order; with
    /// `is_stopping_at_error`, the first one ended the reading.
    pub warning_items: Vec<String>,
    /// Fields nested deeper than `max_input_nesting_level`.
    pub nesting_exceeded_count: usize,
}

/// php-src's `rfc1867_post_handler()`: the fields of a
/// `multipart/form-data` body go to `post_array`, the files are returned.
/// Each limit is php-src's: past `max_multipart_body_parts` or on garbled
/// headers the reading stops; fields past `max_input_vars` and files past
/// `max_file_uploads` are dropped (one warning each); a file whose field
/// name has unbalanced brackets is skipped. With `is_stopping_at_error`
/// (`request_parse_body()`, which throws) the first warning ends it.
pub fn read_multipart_form(
    post_array: &mut PhpArray,
    body_bytes: &[u8],
    boundary_bytes: &[u8],
    multipart_limit: &MultipartLimit,
    is_stopping_at_error: bool,
) -> MultipartForm {
    let mut multipart_form = MultipartForm::default();
    let body_part_limit = if multipart_limit.max_multipart_body_parts < 0 {
        multipart_limit
            .max_input_vars
            .saturating_add(multipart_limit.max_file_uploads)
    } else {
        multipart_limit.max_multipart_body_parts
    };
    // php-src keeps the limit in an `int`.
    let body_part_limit = body_part_limit as i32;
    let mut body_parts_left = i64::from(body_part_limit);
    let mut uploads_left = multipart_limit.max_file_uploads;
    let mut variable_count = 0i64;
    let mut form_size_limit = 0i64;
    let mut anonymous_index = 0u32;
    for multipart_part in split_multipart_part_items(body_bytes, boundary_bytes) {
        if !multipart_part.has_disposition {
            continue;
        }
        body_parts_left -= 1;
        if body_parts_left < 0 {
            multipart_form.warning_items.push(format!(
                "Multipart body parts limit exceeded {body_part_limit}. To increase the limit change max_multipart_body_parts in php.ini."
            ));
            return multipart_form;
        }
        let content_bytes = multipart_part.content_bytes;
        if let (Some(field_name), None) = (&multipart_part.field_name, &multipart_part.file_name) {
            variable_count += 1;
            if variable_count <= multipart_limit.max_input_vars {
                let register_outcome = register_request_variable(
                    post_array,
                    field_name,
                    PhpValue::String(PhpString::from(content_bytes.clone())),
                    &multipart_limit.variable_registration,
                );
                if register_outcome == RegisterOutcome::NestingExceeded {
                    multipart_form.nesting_exceeded_count += 1;
                }
            } else if variable_count == multipart_limit.max_input_vars + 1 {
                multipart_form.warning_items.push(format!(
                    "Input variables exceeded {}. To increase the limit change max_input_vars in php.ini.",
                    multipart_limit.max_input_vars
                ));
                if is_stopping_at_error {
                    return multipart_form;
                }
            }
            if field_name.eq_ignore_ascii_case(b"MAX_FILE_SIZE") {
                form_size_limit = parse_c_integer(&content_bytes);
            }
            continue;
        }
        let mut is_skipped = false;
        if !multipart_limit.is_upload_on {
            is_skipped = true;
        } else if uploads_left <= 0 {
            is_skipped = true;
            if uploads_left == 0 {
                uploads_left -= 1;
                multipart_form
                    .warning_items
                    .push("Maximum number of allowable file uploads has been exceeded".to_string());
                if is_stopping_at_error {
                    return multipart_form;
                }
            }
        }
        let Some(file_name) = multipart_part.file_name else {
            // Neither a name nor a file name.
            multipart_form
                .warning_items
                .push("File Upload Mime headers garbled".to_string());
            return multipart_form;
        };
        // A file without a field name is numbered.
        let field_name = multipart_part.field_name.unwrap_or_else(|| {
            anonymous_index += 1;
            (anonymous_index - 1).to_string().into_bytes()
        });
        // "Never repair potential malicious user input": brackets must
        // pair up, and nothing may follow a `]` but a `[`.
        if !is_skipped && !has_balanced_brackets(&field_name) {
            is_skipped = true;
        }
        if is_skipped {
            continue;
        }
        let content_size = content_bytes.len() as i64;
        let error_code = if file_name.is_empty() {
            4
        } else {
            uploads_left -= 1;
            if multipart_limit.upload_max_filesize > 0
                && content_size > multipart_limit.upload_max_filesize
            {
                1
            } else if form_size_limit != 0 && content_size > form_size_limit {
                2
            } else {
                0
            }
        };
        multipart_form.uploaded_items.push((
            UploadedFile {
                field_name,
                file_name,
                mime_type: multipart_part.mime_type,
                content_bytes: if error_code == 0 {
                    content_bytes
                } else {
                    Vec::new()
                },
            },
            error_code,
        ));
    }
    multipart_form
}

/// php-src's check of an uploaded file's field name.
fn has_balanced_brackets(field_name: &[u8]) -> bool {
    let field_name = &field_name[..field_name
        .iter()
        .position(|name_byte| *name_byte == 0)
        .unwrap_or(field_name.len())];
    let mut open_count = 0i64;
    for (byte_index, name_byte) in field_name.iter().enumerate() {
        if *name_byte == b'[' {
            open_count += 1;
        } else if *name_byte == b']' {
            open_count -= 1;
            if let Some(next_byte) = field_name.get(byte_index + 1)
                && *next_byte != b'['
            {
                return false;
            }
        }
        if open_count < 0 {
            return false;
        }
    }
    open_count == 0
}

/// C's `strtoll(text, NULL, 10)`: leading white space, a sign, digits;
/// clamped on overflow.
fn parse_c_integer(text_bytes: &[u8]) -> i64 {
    let mut byte_index = text_bytes
        .iter()
        .position(|text_byte| !is_c_space(*text_byte))
        .unwrap_or(text_bytes.len());
    let mut is_negative = false;
    if let Some(sign_byte @ (b'+' | b'-')) = text_bytes.get(byte_index) {
        is_negative = *sign_byte == b'-';
        byte_index += 1;
    }
    let mut parsed_value: i64 = 0;
    for digit_byte in &text_bytes[byte_index.min(text_bytes.len())..] {
        if !digit_byte.is_ascii_digit() {
            break;
        }
        let digit_value = i64::from(digit_byte - b'0');
        parsed_value = if is_negative {
            parsed_value.saturating_mul(10).saturating_sub(digit_value)
        } else {
            parsed_value.saturating_mul(10).saturating_add(digit_value)
        };
    }
    parsed_value
}

/// The parts of a `multipart/form-data` body, in order, between the
/// `--boundary` delimiters.
pub fn split_multipart_part_items(body_bytes: &[u8], boundary_bytes: &[u8]) -> Vec<MultipartPart> {
    let mut part_items = Vec::new();
    if boundary_bytes.is_empty() {
        return part_items;
    }
    let mut delimiter_bytes = b"--".to_vec();
    delimiter_bytes.extend_from_slice(boundary_bytes);
    let mut part_start = match find_bytes(body_bytes, &delimiter_bytes, 0) {
        Some(found_index) => found_index + delimiter_bytes.len(),
        None => return part_items,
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
        // php-src's `multipart_buffer_read()`: the part ends at
        // `\n--boundary`, without the `\r` before it.
        let mut next_delimiter = b"\n".to_vec();
        next_delimiter.extend_from_slice(&delimiter_bytes);
        let (content_end, next_start) = match find_bytes(body_bytes, &next_delimiter, content_start)
        {
            Some(found_index) => {
                let content_end =
                    if found_index > content_start && body_bytes[found_index - 1] == b'\r' {
                        found_index - 1
                    } else {
                        found_index
                    };
                (content_end, found_index + next_delimiter.len())
            }
            None => match find_bytes(body_bytes, &delimiter_bytes, content_start) {
                Some(found_index) => (found_index, found_index + delimiter_bytes.len()),
                None => break,
            },
        };
        let mut multipart_part = MultipartPart {
            has_disposition: false,
            field_name: None,
            file_name: None,
            mime_type: Vec::new(),
            content_bytes: body_bytes[content_start..content_end].to_vec(),
        };
        for header_line in header_bytes.split(|header_byte| *header_byte == b'\n') {
            let header_line = header_line.strip_suffix(b"\r").unwrap_or(header_line);
            let Some(colon_index) = header_line.iter().position(|line_byte| *line_byte == b':')
            else {
                continue;
            };
            let header_name = header_line[..colon_index].to_ascii_lowercase();
            let header_value = trim_leading_space(&header_line[colon_index + 1..]);
            if header_name == b"content-disposition" {
                multipart_part.has_disposition = true;
                multipart_part.field_name = read_disposition_parameter(header_value, b"name");
                multipart_part.file_name = read_disposition_parameter(header_value, b"filename")
                    .map(|file_name| strip_file_path(&file_name));
            } else if header_name == b"content-type" {
                multipart_part.mime_type = header_value.to_vec();
            }
        }
        part_items.push(multipart_part);
        part_start = next_start;
        if part_start >= body_bytes.len() {
            break;
        }
    }
    part_items
}

/// The `boundary` parameter of a `multipart/form-data` content type, as
/// php-src's `rfc1867.c` finds it; the error is PHP's message when it is
/// missing or its quote isn't closed.
pub fn read_boundary_parameter(content_type: &[u8]) -> Result<Vec<u8>, &'static str> {
    const MISSING_MESSAGE: &str = "Missing boundary in multipart/form-data POST data";
    let lower_type = content_type.to_ascii_lowercase();
    let parameter_index = find_bytes(&lower_type, b"boundary", 0).ok_or(MISSING_MESSAGE)?;
    let equals_index = content_type[parameter_index..]
        .iter()
        .position(|type_byte| *type_byte == b'=')
        .ok_or(MISSING_MESSAGE)?;
    let boundary_bytes = &content_type[parameter_index + equals_index + 1..];
    if let Some(quoted_rest) = boundary_bytes.strip_prefix(b"\"") {
        let quote_end = quoted_rest
            .iter()
            .position(|boundary_byte| *boundary_byte == b'"')
            .ok_or("Invalid boundary in multipart/form-data POST data")?;
        return Ok(quoted_rest[..quote_end].to_vec());
    }
    let end_index = boundary_bytes
        .iter()
        .position(|boundary_byte| *boundary_byte == b';' || *boundary_byte == b',')
        .unwrap_or(boundary_bytes.len());
    Ok(boundary_bytes[..end_index].to_vec())
}

/// Writes an uploaded file to `upload_dir` and adds it to `files_array`
/// (php-src's `rfc1867.c`); a file with an `error_code` is not written,
/// and a file that can't be written gets `UPLOAD_ERR_CANT_WRITE`. The
/// path is kept in the response, so the file goes when the request ends
/// unless `move_uploaded_file()` moves it.
pub fn save_uploaded_file(
    files_array: &mut PhpArray,
    uploaded_file: UploadedFile,
    error_code: i64,
    upload_dir: Vec<u8>,
    file_access: &dyn crate::FileAccess,
    sapi_response: &RefCell<SapiResponse>,
) {
    use std::os::unix::ffi::OsStrExt;
    let mut error_code = error_code;
    let mut temp_path = Vec::new();
    if error_code == 0 {
        let unique_part = format!(
            "php{:06x}{:x}",
            std::process::id() & 0xff_ffff,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed_time| elapsed_time.subsec_nanos())
                .unwrap_or(0)
                ^ (sapi_response.borrow().uploaded_path_items.len() as u32)
        );
        temp_path = upload_dir;
        if !temp_path.ends_with(b"/") {
            temp_path.push(b'/');
        }
        temp_path.extend_from_slice(unique_part.as_bytes());
        let write_result = file_access.write_file_bytes(
            std::path::Path::new(std::ffi::OsStr::from_bytes(&temp_path)),
            &uploaded_file.content_bytes,
            crate::FileWriteMode::ReplaceContent,
        );
        if write_result.is_err() {
            error_code = 7;
            temp_path.clear();
        } else {
            sapi_response
                .borrow_mut()
                .uploaded_path_items
                .push(temp_path.clone());
        }
    }
    let content_size = if error_code == 0 {
        uploaded_file.content_bytes.len() as i64
    } else {
        0
    };
    let field_name = uploaded_file.field_name;
    // `a[b]` puts each part under its own key: `$_FILES['a']['name']['b']`.
    let (base_name, index_suffix) = match field_name.iter().position(|name_byte| *name_byte == b'[')
    {
        Some(bracket_index) => (
            field_name[..bracket_index].to_vec(),
            field_name[bracket_index..].to_vec(),
        ),
        None => (field_name.clone(), Vec::new()),
    };
    let part_items: [(&[u8], PhpValue); 6] = [
        (
            b"name",
            PhpValue::String(PhpString::from(uploaded_file.file_name.clone())),
        ),
        (
            b"full_path",
            PhpValue::String(PhpString::from(uploaded_file.file_name)),
        ),
        (
            b"type",
            PhpValue::String(PhpString::from(uploaded_file.mime_type)),
        ),
        (b"tmp_name", PhpValue::String(PhpString::from(temp_path))),
        (b"error", PhpValue::Int(error_code)),
        (b"size", PhpValue::Int(content_size)),
    ];
    for (part_name, part_value) in part_items {
        let mut variable_name = base_name.clone();
        variable_name.push(b'[');
        variable_name.extend_from_slice(part_name);
        variable_name.push(b']');
        variable_name.extend_from_slice(&index_suffix);
        register_query_variable(files_array, &variable_name, part_value);
    }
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
