//! The response headers: `header()`, `header_remove()`, `headers_list()`,
//! `setcookie()`, `setrawcookie()` and `http_response_code()` (php-src's
//! `main/SAPI.c` `sapi_header_op()` and `ext/standard/head.c`).
//!
//! The command line sends no headers: `header()` keeps none there (only
//! its response code counts) and `headers_list()` is empty, as in PHP. The built-in web server
//! (`nphp -S`) keeps them in the request's [`SapiResponse`] and sends
//! them once the script has run.

use nphp_ext_api::sapi_request::SapiState;
use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString,
    PhpValue,
};

fn read_sapi_state(native_context: &mut dyn NativeContext) -> SapiState {
    native_context
        .get_extension_state()
        .get_state::<SapiState>()
        .clone()
}

/// "Cannot modify header information - headers already sent by ...":
/// true when output has started (and the warning was given).
fn check_headers_sent(native_context: &mut dyn NativeContext) -> bool {
    let Some((output_path, output_line)) = native_context.find_output_start() else {
        // `flush()` sent them before any output.
        let are_headers_sent = read_sapi_state(native_context)
            .sapi_response
            .borrow()
            .are_headers_sent;
        if are_headers_sent {
            native_context.report_diagnostic(
                nphp_ext_api::DiagnosticLevel::Warning,
                "Cannot modify header information - headers already sent".to_string(),
            );
        }
        return are_headers_sent;
    };
    native_context.report_diagnostic(
        nphp_ext_api::DiagnosticLevel::Warning,
        format!(
            "Cannot modify header information - headers already sent by (output started at {output_path}:{output_line})"
        ),
    );
    true
}

/// C's `isspace()`.
fn is_c_space(text_byte: u8) -> bool {
    matches!(text_byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// php-src's `sapi_header_op()` for `SAPI_HEADER_ADD` and
/// `SAPI_HEADER_REPLACE`, which `header()` and `setcookie()` use: false
/// (and php-src's warning, without the function's name) when the headers
/// were sent, or when the header has a line break or a NUL byte (a
/// header can't be split into two: no response splitting); an empty
/// header does nothing.
fn add_header_line(
    native_context: &mut dyn NativeContext,
    header_text: &[u8],
    should_replace: bool,
    response_code: i64,
) -> bool {
    if check_headers_sent(native_context) {
        return false;
    }
    if header_text.is_empty() {
        return false;
    }
    // Trailing white space, line feeds and carriage returns are cut off.
    let mut header_bytes = header_text.to_vec();
    while header_bytes
        .last()
        .is_some_and(|last_byte| is_c_space(*last_byte))
    {
        header_bytes.pop();
    }
    // RFC 7230 deprecates folding: any line break left is refused.
    for header_byte in &header_bytes {
        if *header_byte == b'\n' || *header_byte == b'\r' {
            native_context.report_diagnostic(
                nphp_ext_api::DiagnosticLevel::Warning,
                "Header may not contain more than a single header, new line detected".to_string(),
            );
            return false;
        }
        if *header_byte == 0 {
            native_context.report_diagnostic(
                nphp_ext_api::DiagnosticLevel::Warning,
                "Header may not contain NUL bytes".to_string(),
            );
            return false;
        }
    }
    let sapi_state = read_sapi_state(native_context);
    // The command line keeps no headers (php's CLI header handler drops
    // them), but their response codes count.
    let is_command_line = sapi_state.sapi_request.is_command_line();
    let sapi_request = sapi_state.sapi_request.clone();
    let mut sapi_response = sapi_state.sapi_response.borrow_mut();
    if header_bytes.len() >= 5 && header_bytes[..5].eq_ignore_ascii_case(b"HTTP/") {
        // A status line: its code becomes the response code (php-src's
        // `sapi_extract_response_code()`: the number after the first
        // space that isn't followed by another, 200 without one).
        let status_code = extract_response_code(&header_bytes);
        update_response_code(&mut sapi_response, status_code);
        sapi_response.status_line = Some(header_bytes);
        return true;
    }
    if let Some(colon_index) = header_bytes
        .iter()
        .position(|header_byte| *header_byte == b':')
    {
        let header_name = &header_bytes[..colon_index];
        if header_name.eq_ignore_ascii_case(b"content-type") {
            // php-src's `sapi_apply_default_charset()`: `text/...` without
            // `charset=` gets `default_charset` (both compared as written),
            // and only then is the header rewritten as `Content-type: ...`.
            let mut value_start = colon_index + 1;
            while header_bytes.get(value_start) == Some(&b' ') {
                value_start += 1;
            }
            let mime_value = header_bytes[value_start..].to_vec();
            if mime_value.starts_with(b"text/")
                && !mime_value
                    .windows(8)
                    .any(|window_bytes| window_bytes == b"charset=")
            {
                header_bytes = b"Content-type: ".to_vec();
                header_bytes.extend_from_slice(&mime_value);
                header_bytes.extend_from_slice(b";charset=UTF-8");
            }
        } else if header_name.eq_ignore_ascii_case(b"location") {
            let current_code = sapi_response.response_code.unwrap_or(200);
            if !(300..=399).contains(&current_code) && current_code != 201 {
                // A redirect: the code the script gave, else 303 for a
                // request other than GET and HEAD over HTTP/1.1 (when the
                // server knows the protocol: php -S, nphp serve), else 302.
                if response_code != 0 {
                    update_response_code(&mut sapi_response, response_code);
                } else if is_protocol_above_one(&sapi_request)
                    && !sapi_request.request_method.is_empty()
                    && sapi_request.request_method != b"HEAD"
                    && sapi_request.request_method != b"GET"
                {
                    update_response_code(&mut sapi_response, 303);
                } else {
                    update_response_code(&mut sapi_response, 302);
                }
            }
        } else if header_name.eq_ignore_ascii_case(b"www-authenticate") {
            update_response_code(&mut sapi_response, 401);
        }
        if should_replace && !is_command_line {
            let header_name = header_bytes[..colon_index].to_vec();
            sapi_response
                .header_items
                .retain(|existing_header| !is_header_named(existing_header, &header_name));
        }
    }
    if !is_command_line {
        sapi_response.header_items.push(header_bytes);
    }
    if response_code != 0 {
        update_response_code(&mut sapi_response, response_code);
    }
    true
}

/// php-src's `sapi_extract_response_code()`.
fn extract_response_code(header_bytes: &[u8]) -> i64 {
    for (byte_index, header_byte) in header_bytes.iter().enumerate() {
        if *header_byte == b' ' && header_bytes.get(byte_index + 1) != Some(&b' ') {
            return parse_c_int(&header_bytes[byte_index + 1..]);
        }
    }
    200
}

/// C's `atoi()`: leading white space, a sign, digits (an `int`).
fn parse_c_int(text_bytes: &[u8]) -> i64 {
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
        parsed_value = parsed_value
            .saturating_mul(10)
            .saturating_add(i64::from(digit_byte - b'0'));
    }
    let parsed_value = if is_negative {
        -parsed_value
    } else {
        parsed_value
    };
    i64::from(parsed_value as i32)
}

/// php-src's `SG(request_info).proto_num > 1000`: only the servers that
/// read the request line themselves (`php -S`, `nphp serve`) know it;
/// php-fpm and php-cgi leave it at HTTP/1.0.
fn is_protocol_above_one(sapi_request: &nphp_ext_api::sapi_request::SapiRequest) -> bool {
    if sapi_request.sapi_name != "cli-server" && sapi_request.sapi_name != "nphp-serve" {
        return false;
    }
    let Some((_, protocol_value)) = sapi_request
        .server_variable_items
        .iter()
        .find(|(variable_name, _)| variable_name == b"SERVER_PROTOCOL")
    else {
        return false;
    };
    let Some(version_bytes) = protocol_value.strip_prefix(b"HTTP/") else {
        return false;
    };
    let version_text = String::from_utf8_lossy(version_bytes);
    let (major_text, minor_text) = version_text.split_once('.').unwrap_or((&version_text, "0"));
    let major_number = major_text.parse::<i64>().unwrap_or(0);
    let minor_number = minor_text.parse::<i64>().unwrap_or(0);
    major_number * 1000 + minor_number > 1000
}

/// `header(string $header, bool $replace = true, int $response_code = 0): void`
pub fn run_header(native_context: &mut dyn NativeContext) -> NativeResult {
    let header_text = native_context.read_string_argument(0);
    let should_replace = native_context.read_bool_argument(1);
    let response_code = native_context.read_int_argument(2);
    add_header_line(
        native_context,
        header_text.get_byte_slice(),
        should_replace,
        response_code,
    );
    Ok(PhpValue::Null)
}

/// php-src's `sapi_update_response_code()`: a new code drops the status
/// line `header("HTTP/...")` set.
fn update_response_code(
    sapi_response: &mut nphp_ext_api::sapi_request::SapiResponse,
    response_code: i64,
) {
    if sapi_response.response_code == Some(response_code) {
        return;
    }
    sapi_response.status_line = None;
    sapi_response.response_code = Some(response_code);
}

fn is_header_named(header_bytes: &[u8], header_name: &[u8]) -> bool {
    header_bytes.len() > header_name.len()
        && header_bytes[header_name.len()] == b':'
        && header_bytes[..header_name.len()].eq_ignore_ascii_case(header_name)
}

/// `header_remove(?string $name = null): void`
pub fn run_header_remove(native_context: &mut dyn NativeContext) -> NativeResult {
    let header_name = native_context.read_optional_string_argument(0);
    if check_headers_sent(native_context) {
        return Ok(PhpValue::Null);
    }
    if let Some(header_name) = &header_name
        && header_name.get_byte_slice().contains(&b':')
    {
        // php-src reports it through sapi_error(): without the function's
        // name.
        native_context.report_diagnostic(
            nphp_ext_api::DiagnosticLevel::Warning,
            "Header to delete may not contain colon.".to_string(),
        );
        return Ok(PhpValue::Null);
    }
    let sapi_state = read_sapi_state(native_context);
    let mut sapi_response = sapi_state.sapi_response.borrow_mut();
    match header_name {
        None => sapi_response.header_items.clear(),
        Some(header_name) => sapi_response.header_items.retain(|existing_header| {
            !is_header_named(existing_header, header_name.get_byte_slice())
        }),
    }
    Ok(PhpValue::Null)
}

/// `headers_list(): array`
pub fn run_headers_list(native_context: &mut dyn NativeContext) -> NativeResult {
    let sapi_state = read_sapi_state(native_context);
    if sapi_state.sapi_request.is_command_line() {
        return Ok(PhpValue::Array(PhpArray::create_empty()));
    }
    let mut header_items: Vec<PhpValue> = sapi_state
        .sapi_response
        .borrow()
        .header_items
        .iter()
        .map(|header_bytes| PhpValue::String(PhpString::from(header_bytes.as_slice())))
        .collect();
    // Once output started the headers were sent, with the default
    // content type when the script set none.
    let has_content_type = sapi_state
        .sapi_response
        .borrow()
        .header_items
        .iter()
        .any(|header_bytes| is_header_named(header_bytes, b"content-type"));
    if !has_content_type && native_context.find_output_start().is_some() {
        header_items.push(PhpValue::from("Content-type: text/html; charset=UTF-8"));
    }
    Ok(PhpValue::Array(PhpArray::create_list(header_items)))
}

/// `http_response_code(int $response_code = 0): int|bool`
pub fn run_http_response_code(native_context: &mut dyn NativeContext) -> NativeResult {
    let new_code = native_context.read_int_argument(0);
    let sapi_state = read_sapi_state(native_context);
    if new_code != 0 {
        let output_start = native_context.find_output_start();
        let are_headers_sent =
            output_start.is_some() || sapi_state.sapi_response.borrow().are_headers_sent;
        if are_headers_sent {
            match output_start {
                Some((output_path, output_line)) => native_context.report_warning(&format!(
                    "Cannot set response code - headers already sent (output started at {output_path}:{output_line})"
                )),
                None => native_context
                    .report_warning("Cannot set response code - headers already sent"),
            }
            return Ok(PhpValue::Bool(false));
        }
        if sapi_state.sapi_response.borrow().status_line.is_some() {
            native_context.report_warning(
                "Calling http_response_code() after header('HTTP/...') has no effect",
            );
        }
        // Set as it is: the status line `header()` set stays.
        let mut sapi_response = sapi_state.sapi_response.borrow_mut();
        let old_code = sapi_response.response_code.replace(new_code);
        return Ok(match old_code {
            Some(old_code) if old_code != 0 => PhpValue::Int(old_code),
            _ => PhpValue::Bool(true),
        });
    }
    Ok(sapi_state
        .sapi_response
        .borrow()
        .response_code
        .filter(|response_code| *response_code != 0)
        .map_or(PhpValue::Bool(false), PhpValue::Int))
}

/// The characters php-src refuses in a cookie's value (raw), path and
/// domain (`ILLEGAL_COOKIE_CHARACTER`).
const ILLEGAL_COOKIE_TEXT: &str =
    "\",\", \";\", \" \", \"\\t\", \"\\r\", \"\\n\", \"\\013\", or \"\\014\"";

/// php-src's `strpbrk()` on a C string: whether the text, up to its first
/// NUL byte, has one of `illegal_bytes`.
fn has_illegal_byte(text_bytes: &[u8], illegal_bytes: &[u8]) -> bool {
    text_bytes
        .iter()
        .take_while(|text_byte| **text_byte != 0)
        .any(|text_byte| illegal_bytes.contains(text_byte))
}

/// `setcookie()` (`is_raw` false: the value is URL-encoded) and
/// `setrawcookie()` (php-src's `php_setcookie_common()` and
/// `php_setcookie()`).
pub fn run_set_cookie(native_context: &mut dyn NativeContext, is_raw: bool) -> NativeResult {
    let function_name = native_context.get_function_name();
    let cookie_name = native_context.read_string_argument(0);
    let cookie_value = native_context.read_string_argument(1);
    let expires_argument = native_context.read_argument(2);
    let mut expires_time = 0;
    let mut cookie_path = native_context.read_string_argument(3);
    let mut cookie_domain = native_context.read_string_argument(4);
    let mut is_secure = native_context.read_bool_argument(5);
    let mut is_http_only = native_context.read_bool_argument(6);
    let mut same_site = PhpString::from("");
    let mut is_partitioned = false;
    match expires_argument.resolve_reference() {
        PhpValue::Array(option_array) => {
            if native_context.get_argument_count() > 3 {
                return Err(NativeError::create_throw(
                    "ArgumentCountError",
                    format!(
                        "{function_name}(): Expects exactly 3 arguments when argument #3 ($expires_or_options) is an array"
                    ),
                ));
            }
            for (option_key, option_value) in option_array.iterate_entry_items() {
                let ArrayKey::String(option_name) = option_key else {
                    return Err(NativeError::create_value_error(format!(
                        "{function_name}(): option array cannot have numeric keys"
                    )));
                };
                let option_value = option_value.resolve_reference();
                match option_name
                    .convert_to_lossy_text()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "expires" => expires_time = native_context.convert_to_int(&option_value),
                    "path" => cookie_path = native_context.convert_to_string(&option_value)?,
                    "domain" => cookie_domain = native_context.convert_to_string(&option_value)?,
                    "secure" => is_secure = native_context.convert_to_bool(&option_value),
                    "httponly" => is_http_only = native_context.convert_to_bool(&option_value),
                    "samesite" => same_site = native_context.convert_to_string(&option_value)?,
                    "partitioned" => is_partitioned = native_context.convert_to_bool(&option_value),
                    _ => {
                        return Err(NativeError::create_value_error(format!(
                            "{function_name}(): option \"{}\" is invalid",
                            option_name.convert_to_lossy_text()
                        )));
                    }
                }
            }
        }
        _ => expires_time = native_context.read_int_argument(2),
    }
    if cookie_name.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "name",
            "cannot be empty",
        ));
    }
    if has_illegal_byte(cookie_name.get_byte_slice(), b"=,; \t\r\n\x0b\x0c") {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "name",
            &format!("cannot contain \"=\", {ILLEGAL_COOKIE_TEXT}"),
        ));
    }
    if is_raw && has_illegal_byte(cookie_value.get_byte_slice(), b",; \t\r\n\x0b\x0c") {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "value",
            &format!("cannot contain {ILLEGAL_COOKIE_TEXT}"),
        ));
    }
    if has_illegal_byte(cookie_path.get_byte_slice(), b",; \t\r\n\x0b\x0c") {
        return Err(NativeError::create_value_error(format!(
            "{function_name}(): \"path\" option cannot contain {ILLEGAL_COOKIE_TEXT}"
        )));
    }
    if has_illegal_byte(cookie_domain.get_byte_slice(), b",; \t\r\n\x0b\x0c") {
        return Err(NativeError::create_value_error(format!(
            "{function_name}(): \"domain\" option cannot contain {ILLEGAL_COOKIE_TEXT}"
        )));
    }
    if expires_time >= 253_402_300_800 {
        return Err(NativeError::create_value_error(format!(
            "{function_name}(): \"expires\" option cannot have a year greater than 9999"
        )));
    }
    if is_partitioned && !is_secure {
        return Err(NativeError::create_value_error(format!(
            "{function_name}(): \"partitioned\" option cannot be used without \"secure\" option"
        )));
    }
    let mut cookie_bytes = b"Set-Cookie: ".to_vec();
    cookie_bytes.extend_from_slice(cookie_name.get_byte_slice());
    if cookie_value.is_empty() {
        cookie_bytes
            .extend_from_slice(b"=deleted; expires=Thu, 01 Jan 1970 00:00:01 GMT; Max-Age=0");
    } else {
        cookie_bytes.push(b'=');
        if is_raw {
            cookie_bytes.extend_from_slice(cookie_value.get_byte_slice());
        } else {
            cookie_bytes
                .extend_from_slice(encode_cookie_value(cookie_value.get_byte_slice()).as_bytes());
        }
        if expires_time > 0 {
            let now_seconds = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed_time| elapsed_time.as_secs() as i64)
                .unwrap_or(0);
            cookie_bytes.extend_from_slice(
                format!(
                    "; expires={}; Max-Age={}",
                    format_cookie_date(expires_time),
                    (expires_time - now_seconds).max(0)
                )
                .as_bytes(),
            );
        }
    }
    if !cookie_path.is_empty() {
        cookie_bytes.extend_from_slice(b"; path=");
        cookie_bytes.extend_from_slice(cookie_path.get_byte_slice());
    }
    if !cookie_domain.is_empty() {
        cookie_bytes.extend_from_slice(b"; domain=");
        cookie_bytes.extend_from_slice(cookie_domain.get_byte_slice());
    }
    if is_secure {
        cookie_bytes.extend_from_slice(b"; secure");
    }
    if is_http_only {
        cookie_bytes.extend_from_slice(b"; HttpOnly");
    }
    if !same_site.is_empty() {
        cookie_bytes.extend_from_slice(b"; SameSite=");
        cookie_bytes.extend_from_slice(same_site.get_byte_slice());
    }
    if is_partitioned {
        cookie_bytes.extend_from_slice(b"; Partitioned");
    }
    // The header goes through `header()`'s checks: a NUL byte or a line
    // break anywhere (the name after a NUL, the value, `samesite`) gives
    // php-src's warning and false, never a second header.
    Ok(PhpValue::Bool(add_header_line(
        native_context,
        &cookie_bytes,
        false,
        0,
    )))
}

/// `rawurlencode()`.
fn encode_cookie_value(value_bytes: &[u8]) -> String {
    let mut encoded_text = String::with_capacity(value_bytes.len());
    for value_byte in value_bytes {
        match value_byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded_text.push(*value_byte as char)
            }
            _ => encoded_text.push_str(&format!("%{value_byte:02X}")),
        }
    }
    encoded_text
}

/// `D, d M Y H:i:s \G\M\T` in UTC.
fn format_cookie_date(unix_time: i64) -> String {
    let time_value = unix_time as libc::time_t;
    // SAFETY: gmtime_r fills the zeroed struct.
    let gmt_time = unsafe {
        let mut gmt_time: libc::tm = std::mem::zeroed();
        libc::gmtime_r(&time_value, &mut gmt_time);
        gmt_time
    };
    const DAY_NAME_ITEMS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTH_NAME_ITEMS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{}, {:02} {} {} {:02}:{:02}:{:02} GMT",
        DAY_NAME_ITEMS[gmt_time.tm_wday.clamp(0, 6) as usize],
        gmt_time.tm_mday,
        MONTH_NAME_ITEMS[gmt_time.tm_mon.clamp(0, 11) as usize],
        gmt_time.tm_year + 1900,
        gmt_time.tm_hour,
        gmt_time.tm_min,
        gmt_time.tm_sec
    )
}
