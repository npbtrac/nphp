//! The response headers: `header()`, `header_remove()`, `headers_list()`,
//! `setcookie()`, `setrawcookie()` and `http_response_code()` (php-src's
//! `main/SAPI.c` `sapi_header_op()` and `ext/standard/head.c`).
//!
//! The command line sends no headers: `header()` does nothing there and
//! `headers_list()` is empty, as in PHP. The built-in web server
//! (`nphp -S`) keeps them in the request's [`SapiResponse`] and sends
//! them once the script has run.

use nphp_ext_api::sapi_request::SapiState;
use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeResult, PhpArray, PhpString, PhpValue,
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

/// `header(string $header, bool $replace = true, int $response_code = 0): void`
pub fn run_header(native_context: &mut dyn NativeContext) -> NativeResult {
    let header_text = native_context.read_string_argument(0);
    let should_replace = native_context.read_bool_argument(1);
    let response_code = native_context.read_int_argument(2);
    if check_headers_sent(native_context) {
        return Ok(PhpValue::Null);
    }
    let sapi_state = read_sapi_state(native_context);
    if sapi_state.sapi_request.is_command_line() {
        return Ok(PhpValue::Null);
    }
    let mut header_bytes = header_text.get_byte_slice().to_vec();
    while header_bytes
        .last()
        .is_some_and(|last_byte| last_byte.is_ascii_whitespace())
    {
        header_bytes.pop();
    }
    if header_bytes.contains(&b'\n') || header_bytes.contains(&b'\r') {
        native_context
            .report_warning("Header may not contain more than a single header, new line detected");
        return Ok(PhpValue::Null);
    }
    if header_bytes.contains(&0) {
        native_context.report_warning("Header may not contain NUL bytes");
        return Ok(PhpValue::Null);
    }
    let mut sapi_response = sapi_state.sapi_response.borrow_mut();
    if header_bytes.len() >= 5 && header_bytes[..5].eq_ignore_ascii_case(b"HTTP/") {
        // A status line: its code becomes the response code.
        let status_code = header_bytes
            .split(|header_byte| *header_byte == b' ')
            .nth(1)
            .and_then(|code_bytes| std::str::from_utf8(code_bytes).ok())
            .and_then(|code_text| code_text.parse::<i64>().ok());
        if let Some(status_code) = status_code {
            update_response_code(&mut sapi_response, status_code);
            sapi_response.status_line = Some(header_bytes.to_vec());
        }
        return Ok(PhpValue::Null);
    }
    let Some(colon_index) = header_bytes
        .iter()
        .position(|header_byte| *header_byte == b':')
    else {
        return Ok(PhpValue::Null);
    };
    let header_name = header_bytes[..colon_index].to_vec();
    if header_name.eq_ignore_ascii_case(b"content-type") {
        // php-src's `sapi_apply_default_charset()`: `text/...` without a
        // charset gets `default_charset`, and only then is the header
        // rewritten as `Content-type: ...`; otherwise it stays as written.
        let mime_value = header_bytes[colon_index + 1..].trim_ascii().to_vec();
        if mime_value.len() >= 5
            && mime_value[..5].eq_ignore_ascii_case(b"text/")
            && !mime_value
                .to_ascii_lowercase()
                .windows(7)
                .any(|window_bytes| window_bytes == b"charset")
        {
            header_bytes = b"Content-type: ".to_vec();
            header_bytes.extend_from_slice(&mime_value);
            header_bytes.extend_from_slice(b";charset=UTF-8");
        }
    } else if header_name.eq_ignore_ascii_case(b"location") {
        let current_code = sapi_response.response_code.unwrap_or(200);
        if !(300..400).contains(&current_code) && current_code != 201 && response_code == 0 {
            update_response_code(&mut sapi_response, 302);
        }
    } else if header_name.eq_ignore_ascii_case(b"www-authenticate") && response_code == 0 {
        update_response_code(&mut sapi_response, 401);
    }
    if should_replace {
        sapi_response
            .header_items
            .retain(|existing_header| !is_header_named(existing_header, &header_name));
    }
    sapi_response.header_items.push(header_bytes);
    if response_code > 0 {
        update_response_code(&mut sapi_response, response_code);
    }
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
        if native_context.find_output_start().is_some()
            && !sapi_state.sapi_request.is_command_line()
        {
            native_context.report_warning(
                "Cannot set response code - headers already sent (output started at unknown:0)",
            );
            return Ok(PhpValue::Bool(false));
        }
        let mut sapi_response = sapi_state.sapi_response.borrow_mut();
        let old_code = sapi_response.response_code;
        update_response_code(&mut sapi_response, new_code);
        return Ok(match old_code {
            Some(old_code) => PhpValue::Int(old_code),
            None => PhpValue::Bool(true),
        });
    }
    Ok(sapi_state
        .sapi_response
        .borrow()
        .response_code
        .map_or(PhpValue::Bool(false), PhpValue::Int))
}

/// `setcookie()` (`is_raw` false: the value is URL-encoded) and
/// `setrawcookie()`.
pub fn run_set_cookie(native_context: &mut dyn NativeContext, is_raw: bool) -> NativeResult {
    let cookie_name = native_context.read_string_argument(0);
    let cookie_value = native_context.read_string_argument(1);
    let expires_argument = native_context.read_argument(2);
    let mut expires_time = 0;
    let mut cookie_path = native_context
        .read_string_argument(3)
        .convert_to_lossy_text();
    let mut cookie_domain = native_context
        .read_string_argument(4)
        .convert_to_lossy_text();
    let mut is_secure = native_context.read_bool_argument(5);
    let mut is_http_only = native_context.read_bool_argument(6);
    let mut same_site = String::new();
    let mut is_partitioned = false;
    match expires_argument {
        PhpValue::Array(option_array) => {
            for (option_key, option_value) in option_array.iterate_entry_items() {
                let ArrayKey::String(option_name) = option_key else {
                    continue;
                };
                let option_text = native_context
                    .convert_to_string(option_value)
                    .map(|option_text| option_text.convert_to_lossy_text())
                    .unwrap_or_default();
                match option_name
                    .convert_to_lossy_text()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "expires" => expires_time = option_text.trim().parse::<i64>().unwrap_or(0),
                    "path" => cookie_path = option_text,
                    "domain" => cookie_domain = option_text,
                    "secure" => is_secure = !option_text.is_empty() && option_text != "0",
                    "httponly" => is_http_only = !option_text.is_empty() && option_text != "0",
                    "samesite" => same_site = option_text,
                    "partitioned" => is_partitioned = !option_text.is_empty() && option_text != "0",
                    _ => {}
                }
            }
        }
        PhpValue::Int(expires_value) => expires_time = expires_value,
        _ => {}
    }
    if cookie_name.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "name",
            "cannot be empty",
        ));
    }
    if cookie_name
        .get_byte_slice()
        .iter()
        .any(|name_byte| b"=,; \t\r\n\x0b\x0c".contains(name_byte))
    {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "name",
            "cannot contain \"=\", \",\", \";\", \" \", \"\\t\", \"\\r\", \"\\n\", \"\\013\", or \"\\014\"",
        ));
    }
    if check_headers_sent(native_context) {
        return Ok(PhpValue::Bool(false));
    }
    let sapi_state = read_sapi_state(native_context);
    if sapi_state.sapi_request.is_command_line() {
        return Ok(PhpValue::Bool(true));
    }
    let mut cookie_text = format!("Set-Cookie: {}=", cookie_name.convert_to_lossy_text());
    if cookie_value.is_empty() {
        cookie_text.push_str("deleted; expires=Thu, 01 Jan 1970 00:00:01 GMT; Max-Age=0");
    } else {
        if is_raw {
            cookie_text.push_str(&cookie_value.convert_to_lossy_text());
        } else {
            cookie_text.push_str(&encode_cookie_value(cookie_value.get_byte_slice()));
        }
        if expires_time > 0 {
            let now_seconds = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed_time| elapsed_time.as_secs() as i64)
                .unwrap_or(0);
            cookie_text.push_str(&format!(
                "; expires={}; Max-Age={}",
                format_cookie_date(expires_time),
                (expires_time - now_seconds).max(0)
            ));
        }
    }
    if !cookie_path.is_empty() {
        cookie_text.push_str("; path=");
        cookie_text.push_str(&cookie_path);
    }
    if !cookie_domain.is_empty() {
        cookie_text.push_str("; domain=");
        cookie_text.push_str(&cookie_domain);
    }
    if is_secure {
        cookie_text.push_str("; secure");
    }
    if is_http_only {
        cookie_text.push_str("; HttpOnly");
    }
    if !same_site.is_empty() {
        cookie_text.push_str("; SameSite=");
        cookie_text.push_str(&same_site);
    }
    if is_partitioned {
        cookie_text.push_str("; Partitioned");
    }
    sapi_state
        .sapi_response
        .borrow_mut()
        .header_items
        .push(cookie_text.into_bytes());
    Ok(PhpValue::Bool(true))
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
